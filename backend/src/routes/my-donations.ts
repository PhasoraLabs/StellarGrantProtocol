import { Router, Response, RequestHandler } from "express";
import { z } from "zod";
import { FeeCollection } from "../entities/FeeCollection";
import { Grant } from "../entities/Grant";
import { Between, DataSource, In, LessThanOrEqual, MoreThanOrEqual } from "typeorm";
import { validateQuery } from "../middlewares/validation-middleware";
import { ExportService, exportService as defaultExportService } from "../services/export-service";
import {
  DEFAULT_LIMIT,
  MAX_LIMIT,
  MAX_PAGE,
  MIN_LIMIT,
  calculatePaginationMeta,
  getPaginationOffset,
  normalizePagination,
} from "../utils/pagination";

/** YYYY-MM-DD, optionally followed by a time and a mandatory UTC offset. */
const ISO_DATE_RE =
  /^(\d{4})-(\d{2})-(\d{2})(?:T\d{2}:\d{2}(?::\d{2}(?:\.\d{1,3})?)?(?:Z|[+-]\d{2}:\d{2}))?$/;

/**
 * Parse an ISO 8601 date or date-time. A date-only value is read as UTC and,
 * when `endOfDay` is set, extends to the last millisecond of that day so that
 * `?to=2026-01-31` includes donations made on the 31st.
 */
export function parseIsoDateParam(value: string, endOfDay = false): Date | null {
  const match = ISO_DATE_RE.exec(value);
  if (!match) return null;

  const [, y, m, d] = match.map(Number);
  const day = new Date(Date.UTC(y, m - 1, d));
  if (day.getUTCFullYear() !== y || day.getUTCMonth() !== m - 1 || day.getUTCDate() !== d) {
    return null; // e.g. 2026-02-30
  }

  if (value.length === 10) {
    return endOfDay ? new Date(day.getTime() + 24 * 60 * 60 * 1000 - 1) : day;
  }

  const parsed = new Date(value);
  return Number.isNaN(parsed.getTime()) ? null : parsed;
}

const isoDateParam = (name: string, endOfDay: boolean) =>
  z
    .string()
    .trim()
    .max(40, `${name} must be at most 40 characters`)
    .transform((value, ctx) => {
      const date = parseIsoDateParam(value, endOfDay);
      if (!date) {
        ctx.addIssue({
          code: z.ZodIssueCode.custom,
          message: `${name} must be a valid ISO 8601 date (e.g. 2026-01-31 or 2026-01-31T12:00:00Z)`,
        });
        return z.NEVER;
      }
      return date;
    });

/**
 * Query params for GET /my-donations.
 * - token:  optional token symbol filter (e.g. XLM, USDC)
 * - from / to: optional inclusive ISO 8601 date range on the donation timestamp
 * - format: json (default) or csv (full filtered history as an attachment)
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
    from: isoDateParam("from", false).optional(),
    to: isoDateParam("to", true).optional(),
    format: z.enum(["json", "csv"]).default("json"),
    limit: z.coerce.number().int().min(MIN_LIMIT).max(MAX_LIMIT).default(DEFAULT_LIMIT),
    offset: z.coerce.number().int().min(0).max(Number.MAX_SAFE_INTEGER).optional(),
    page: z.coerce.number().int().min(1).max(MAX_PAGE).optional(),
  })
  .refine((query) => !(query.offset !== undefined && query.page !== undefined), {
    message: "Cannot combine ?offset= and ?page= parameters",
    path: ["offset"],
  })
  .refine((query) => !(query.from && query.to && query.from > query.to), {
    message: "from must be on or before to",
    path: ["from"],
  });

type MyDonationsQuery = z.infer<typeof myDonationsQuerySchema>;

function createdAtFilter(from?: Date, to?: Date) {
  if (from && to) return Between(from, to);
  if (from) return MoreThanOrEqual(from);
  if (to) return LessThanOrEqual(to);
  return undefined;
}

/**
 * `auth` must be a signature-verifying middleware that sets req.user.stellarAddress
 * (#1207); the header-trusting authMiddleware must never be used here.
 */
export function buildMyDonationsRouter(
  dataSource: DataSource,
  auth: RequestHandler,
  exportService: Pick<ExportService, "exportDonationsCsv"> = defaultExportService,
) {
  const router = Router();

  const loadGrantMap = async (grantIds: number[]) => {
    const ids = [...new Set(grantIds)];
    const grants = ids.length
      ? await dataSource.getRepository(Grant).find({ where: { id: In(ids) } })
      : [];
    return Object.fromEntries(grants.map((g: any) => [g.id, g])) as Record<number, Grant>;
  };

  // GET /?token=XLM&from=2026-01-01&to=2026-01-31&limit=20&page=1 (or &offset=0, or &format=csv)
  // The schema transforms from/to into Dates, so its input and output types differ.
  router.get("/", auth, validateQuery(myDonationsQuerySchema as z.ZodTypeAny), async (req: any, res: Response, next) => {
    try {
      const funderAddress = req.user?.stellarAddress;
      if (!funderAddress) {
        res.status(401).json({ error: "Signed authentication required" });
        return;
      }

      const { token, from, to, format, limit: rawLimit, offset: rawOffset, page: rawPage } =
        req.validatedQuery as MyDonationsQuery;

      const feeRepo = dataSource.getRepository(FeeCollection);
      const where: Record<string, unknown> = { funderAddress };
      if (token) where.token = token;
      const createdAt = createdAtFilter(from, to);
      if (createdAt) where.createdAt = createdAt;

      if (format === "csv") {
        // Full filtered history (pagination does not apply to exports).
        const rows: FeeCollection[] = await feeRepo.find({
          where,
          order: { createdAt: "DESC", id: "DESC" },
        });
        const grantMap = await loadGrantMap(rows.map((d) => d.grantId));
        const csv = exportService.exportDonationsCsv(
          rows.map((d) => ({
            grantId: d.grantId,
            grantTitle: grantMap[d.grantId]?.title ?? null,
            token: d.token,
            amount: d.totalContribution,
            createdAt: d.createdAt,
          })),
        );

        res.status(200);
        res.setHeader("Content-Type", "text/csv; charset=utf-8");
        res.setHeader("Content-Disposition", 'attachment; filename="my-donations.csv"');
        res.setHeader("Cache-Control", "private, no-store");
        res.write(csv);
        res.end();
        return;
      }

      const { page: normalizedPage, limit } = normalizePagination(rawPage, rawLimit);
      const offset = rawOffset ?? getPaginationOffset(normalizedPage, limit);
      const page = rawOffset !== undefined ? Math.floor(offset / limit) + 1 : normalizedPage;

      // The requested page of donation history
      const donations: FeeCollection[] = await feeRepo.find({
        where,
        order: { createdAt: "DESC", id: "DESC" },
        skip: offset,
        take: limit,
      });

      // Totals and count span the funder's full (filtered) history, not just this page.
      // Amounts are stored as strings, so they are summed as BigInt in memory.
      const amounts: Pick<FeeCollection, "token" | "totalContribution">[] =
        await feeRepo.find({ where, select: { token: true, totalContribution: true } });
      const totals: Record<string, string> = {};
      amounts.forEach((d) => {
        totals[d.token] = (BigInt(totals[d.token] ?? "0") + BigInt(d.totalContribution)).toString();
      });

      const grantMap = await loadGrantMap(donations.map((d) => d.grantId));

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
