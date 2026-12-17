import { Router, Response, RequestHandler } from "express";
import { z } from "zod";
import { FeeCollection } from "../entities/FeeCollection";
import { Grant } from "../entities/Grant";
import { DataSource, In } from "typeorm";
import { validateQuery } from "../middlewares/validation-middleware";
import {
  DEFAULT_LIMIT,
  MAX_LIMIT,
  MAX_PAGE,
  MIN_LIMIT,
  calculatePaginationMeta,
  getPaginationOffset,
  normalizePagination,
} from "../utils/pagination";

/**
 * Query params for GET /my-donations.
 * - token:  optional token symbol filter (e.g. XLM, USDC)
 * - limit:  page size, 1..MAX_LIMIT (default DEFAULT_LIMIT)
 * - page / offset: mutually exclusive ways to select the page
 */
export const myDonationsQuerySchema = z
  .object({
    token: z
      .string()
      .trim()
      .min(1, "token must not be empty")
      .max(30, "token must be at most 30 characters")
      .regex(/^[A-Za-z0-9:_-]+$/, "token contains invalid characters")
      .optional(),
    limit: z.coerce.number().int().min(MIN_LIMIT).max(MAX_LIMIT).default(DEFAULT_LIMIT),
    offset: z.coerce.number().int().min(0).max(Number.MAX_SAFE_INTEGER).optional(),
    page: z.coerce.number().int().min(1).max(MAX_PAGE).optional(),
  })
  .refine((query) => !(query.offset !== undefined && query.page !== undefined), {
    message: "Cannot combine ?offset= and ?page= parameters",
    path: ["offset"],
  });

type MyDonationsQuery = z.infer<typeof myDonationsQuerySchema>;

/**
 * `auth` must be a signature-verifying middleware that sets req.user.stellarAddress
 * (#1207); the header-trusting authMiddleware must never be used here.
 */
export function buildMyDonationsRouter(dataSource: DataSource, auth: RequestHandler) {
  const router = Router();

  // GET /?token=TOKEN_SYMBOL&limit=20&page=1 (or &offset=0)
  router.get("/", auth, validateQuery(myDonationsQuerySchema), async (req: any, res: Response, next) => {
    try {
      const funderAddress = req.user?.stellarAddress;
      if (!funderAddress) {
        res.status(401).json({ error: "Signed authentication required" });
        return;
      }

      const { token, limit: rawLimit, offset: rawOffset, page: rawPage } =
        req.validatedQuery as MyDonationsQuery;
      const { page: normalizedPage, limit } = normalizePagination(rawPage, rawLimit);
      const offset = rawOffset ?? getPaginationOffset(normalizedPage, limit);
      const page = rawOffset !== undefined ? Math.floor(offset / limit) + 1 : normalizedPage;

      const feeRepo = dataSource.getRepository(FeeCollection);
      const where: Record<string, unknown> = { funderAddress };
      if (token) where.token = token;

      // The requested page of donation history
      const donations: FeeCollection[] = await feeRepo.find({
        where,
        order: { createdAt: "DESC", id: "DESC" },
        skip: offset,
        take: limit,
      });

      // Totals and count span the funder's full history, not just this page.
      // Amounts are stored as strings, so they are summed as BigInt in memory.
      const amounts: Pick<FeeCollection, "token" | "totalContribution">[] =
        await feeRepo.find({ where, select: { token: true, totalContribution: true } });
      const totals: Record<string, string> = {};
      amounts.forEach((d) => {
        totals[d.token] = (BigInt(totals[d.token] ?? "0") + BigInt(d.totalContribution)).toString();
      });

      const grantIds = [...new Set(donations.map((d) => d.grantId))];
      const grants = grantIds.length
        ? await dataSource.getRepository(Grant).find({ where: { id: In(grantIds) } })
        : [];
      const grantMap = Object.fromEntries(grants.map((g: any) => [g.id, g]));

      res.json({
        donations: donations.map((d) => ({
          grant: grantMap[d.grantId] || null,
          token: d.token,
          amount: d.totalContribution,
          createdAt: d.createdAt,
        })),
        totals,
        meta: {
          ...calculatePaginationMeta(amounts.length, page, limit),
          offset,
        },
      });
    } catch (error) {
      next(error);
    }
  });

  return router;
}
