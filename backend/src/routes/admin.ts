import { Router } from "express";
import { Repository } from "typeorm";
import { z } from "zod";
import { GrantSyncService } from "../services/grant-sync-service";
import { ReconciliationService } from "../services/reconciliation-service";
import { Contributor } from "../entities/Contributor";
import { AuditLog } from "../entities/AuditLog";
import { Grant } from "../entities/Grant";
import { ResponseCacheService } from "../services/response-cache";
import { PlatformConfig } from "../entities/PlatformConfig";
import { FeeCollection } from "../entities/FeeCollection";
import { RateLimitLog } from "../entities/RateLimitLog";
import { validateBody, validateParams, validateRequest, validateQuery } from "../middlewares/validation-middleware";
import { adminBulkActionSchema, adminBlacklistSchema, addressParamSchema, paginationSchema } from "../schemas";
import { calculatePaginationMeta, getPaginationOffset } from "../utils/pagination";

const adminListQuerySchema = paginationSchema.extend({
  sinceMinutes: z.coerce.number().int().min(1).max(24 * 60).default(60),
}).extend({
  limit: z.coerce.number().int().min(1).max(500).default(50),
});

export const buildAdminRouter = (
  grantSyncService: GrantSyncService,
  contributorRepo: Repository<Contributor>,
  auditLogRepo: Repository<AuditLog>,
  responseCache: ResponseCacheService,
  reconciliationService?: ReconciliationService,
) => {
  const router = Router();
  const grantRepo: Repository<Grant> = auditLogRepo.manager.getRepository(Grant);
  const configRepo = auditLogRepo.manager.getRepository(PlatformConfig);
  const feeRepo = auditLogRepo.manager.getRepository(FeeCollection);
  const rateLimitRepo = auditLogRepo.manager.getRepository(RateLimitLog);

  router.post("/sync/:grant_id", validateParams(z.object({ grant_id: z.coerce.number().int().positive() })), async (req, res, next) => {
    try {
      const { grant_id } = (req as any).validatedParams;

      await grantSyncService.syncGrant(grant_id);

      await auditLogRepo.save({
        adminAddress: (req as any).adminAddress,
        action: "SYNC_GRANT",
        target: `grant:${grant_id}`,
        details: `Force synced grant ${grant_id}`,
      });

      res.json({ ok: true, message: `Grant ${grant_id} synced` });
    } catch (error) {
      next(error);
    }
  });

  router.patch("/users/:address/blacklist", validateRequest({ params: addressParamSchema, body: adminBlacklistSchema }), async (req, res, next) => {
    try {
      const { address } = (req as any).validatedParams;
      const { blacklist } = (req as any).validatedBody;

      let contributor = await contributorRepo.findOne({ where: { address } });
      if (!contributor) {
        contributor = contributorRepo.create({ address });
      }

      contributor.isBlacklisted = blacklist;
      await contributorRepo.save(contributor);

      await auditLogRepo.save({
        adminAddress: (req as any).adminAddress,
        action: blacklist ? "BLACKLIST_USER" : "UNBLACKLIST_USER",
        target: `user:${address}`,
        details: `${blacklist ? "Blacklisted" : "Unblacklisted"} user ${address}`,
      });

      res.json({ ok: true, isBlacklisted: blacklist });
    } catch (error) {
      next(error);
    }
  });

  /**
   * POST /admin/grants/bulk
   * Bulk approve, reject, or flag multiple grants atomically.
   * Body: { grantIds: number[], action: "approve" | "reject" | "flag" }
   */
  router.post("/grants/bulk", validateBody(adminBulkActionSchema), async (req, res, next) => {
    try {
      const { grantIds, action } = (req as any).validatedBody;
      const ACTION_STATUS_MAP: Record<string, string> = {
        approve: "approved",
        reject: "rejected",
        flag: "flagged",
      };
      const newStatus = ACTION_STATUS_MAP[action];
      const adminAddress: string = (req as any).adminAddress;

      const results: { id: number; updated: boolean }[] = [];
      const invalidIds: number[] = [];

      await grantRepo.manager.transaction(async (em) => {
        const grants = await em.findByIds(Grant, grantIds);
        const foundIds = new Set(grants.map((g) => g.id));

        for (const id of grantIds) {
          if (!foundIds.has(id)) {
            invalidIds.push(id);
          }
        }

        if (invalidIds.length > 0) {
          throw Object.assign(
            new Error(`Grant IDs not found: ${invalidIds.join(", ")}`),
            { status: 404 },
          );
        }

        for (const grant of grants) {
          grant.status = newStatus;
          results.push({ id: grant.id, updated: true });
        }
        await em.save(grants);

        await em.save(AuditLog, {
          adminAddress,
          action: `BULK_${action.toUpperCase()}`,
          target: `grants:${grantIds.join(",")}`,
          details: JSON.stringify({ grantIds, newStatus }),
        });
      });

      await responseCache.invalidateGrantsAndStats();

      res.json({
        data: {
          action,
          newStatus,
          affected: results.length,
          results,
        },
      });
    } catch (error: any) {
      if (error?.status === 404) {
        res.status(404).json({ error: error.message });
        return;
      }
      next(error);
    }
  });

  /**
   * POST /admin/reconcile
   * Manually trigger a reconciliation run. Returns the result immediately.
   */
  router.post("/reconcile", async (req, res, next) => {
    if (!reconciliationService) {
      res.status(503).json({ error: "Reconciliation service not available" });
      return;
    }
    try {
      const result = await reconciliationService.run();

      await auditLogRepo.save({
        adminAddress: (req as any).adminAddress,
        action: "TRIGGER_RECONCILIATION",
        target: `ledgers:${result.fromLedger}-${result.toLedger}`,
        details: JSON.stringify(result),
      });

      res.json({ ok: true, result });
    } catch (error) {
      next(error);
    }
  });

  /**
   * GET /admin/rate-limits
   * Monitor rate limit "block" events grouped by IP and (optional) address.
   *
   * Query params:
   * - sinceMinutes (default: 60, max: 24h)
   * - limit (default: 50, max: 500)
   */
  router.get("/rate-limits", validateQuery(adminListQuerySchema), async (req, res, next) => {
    try {
      const { page, limit, sinceMinutes } = (req as any).validatedQuery;
      const since = new Date(Date.now() - sinceMinutes * 60 * 1000);

      const rows = await rateLimitRepo.createQueryBuilder("rl")
        .select("rl.ip", "ip")
        .addSelect("rl.address", "address")
        .addSelect("COUNT(*)", "hits")
        .addSelect("MAX(rl.createdAt)", "lastSeenAt")
        .where("rl.createdAt >= :since", { since })
        .groupBy("rl.ip")
        .addGroupBy("rl.address")
        .orderBy("hits", "DESC")
        .offset(getPaginationOffset(page, limit))
        .limit(limit)
        .getRawMany<{ ip: string; address: string | null; hits: string; lastSeenAt: string }>();
      const total = await rateLimitRepo.createQueryBuilder("rl")
        .select("COUNT(DISTINCT (rl.ip || ':' || COALESCE(rl.address, '')))", "count")
        .where("rl.createdAt >= :since", { since })
        .getRawOne<{ count: string }>();

      await auditLogRepo.save({
        adminAddress: (req as any).adminAddress,
        action: "VIEW_RATE_LIMITS",
        target: `params:${sinceMinutes}-${limit}`,
        details: `Viewed rate limits for last ${sinceMinutes} minutes`,
      });

      res.json({
        data: rows.map((r) => ({
          ip: r.ip,
          address: r.address ?? null,
          hits: Number(r.hits),
          lastSeenAt: r.lastSeenAt,
        })),
        meta: { sinceMinutes, ...calculatePaginationMeta(Number(total?.count ?? 0), page, limit) },
      });
    } catch (error) {
      next(error);
    }
  });

  /**
   * GET /admin/reports
   * View all reports
   */
  router.get("/reports", validateQuery(paginationSchema), async (req, res, next) => {
    try {
      const { Report } = await import("../entities/Report");
      const reportRepo = grantRepo.manager.getRepository(Report);
      const { page, limit } = (req as any).validatedQuery;
      const [reports, total] = await reportRepo.findAndCount({
        order: { createdAt: "DESC" },
        relations: ["grant"],
        skip: getPaginationOffset(page, limit),
        take: limit,
      });

      await auditLogRepo.save({
        adminAddress: (req as any).adminAddress,
        action: "VIEW_REPORTS",
        target: "reports:all",
        details: `Viewed reports page ${page} (${reports.length} of ${total})`,
      });

      res.json({ data: reports, meta: calculatePaginationMeta(total, page, limit) });
    } catch (error) {
      next(error);
    }
  });

  return router;
};
