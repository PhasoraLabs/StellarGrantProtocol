import { Router } from "express";
import { Repository } from "typeorm";
import { createHash } from "crypto";
import { Grant } from "../entities/Grant";
import { GrantView } from "../entities/GrantView";
import { env } from "../config/env";

function hashViewer(raw: string): string {
  return createHash("sha256").update(raw).digest("hex").slice(0, 16);
}

function hourBucket(now: Date): string {
  return `${now.getUTCFullYear()}${String(now.getUTCMonth() + 1).padStart(2, "0")}${String(now.getUTCDate()).padStart(2, "0")}${String(now.getUTCHours()).padStart(2, "0")}`;
}

type Period = "day" | "week" | "month";

export const buildAnalyticsRouter = (
  grantRepo: Repository<Grant>,
  grantViewRepo: Repository<GrantView>,
) => {
  const router = Router();

  /**
   * @openapi
   * /analytics/grants/{id}/view:
   *   post:
   *     summary: Record a grant page view
   *     description: >
   *       Records a page view for a grant. Views are deduplicated to one per
   *       viewer per UTC hour. The viewer is identified by the
   *       `x-user-address` request header when present, falling back to the
   *       client IP address. The raw identifier is hashed (SHA-256, first 16
   *       hex chars) before storage so no PII is persisted.
   *     parameters:
   *       - in: path
   *         name: id
   *         required: true
   *         schema:
   *           type: integer
   *         description: Grant ID
   *     responses:
   *       201:
   *         description: View recorded
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   type: object
   *                   properties:
   *                     recorded:
   *                       type: boolean
   *                       example: true
   *       200:
   *         description: View already counted this hour (idempotent)
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   type: object
   *                   properties:
   *                     recorded:
   *                       type: boolean
   *                       example: false
   *                     reason:
   *                       type: string
   *                       example: Already counted this hour
   *       400:
   *         description: Invalid grant id
   */
  router.post("/grants/:id/view", async (req, res, next) => {
    try {
      const grantId = Number(req.params.id);
      if (Number.isNaN(grantId)) {
        res.status(400).json({ error: "Invalid grant id" });
        return;
      }

      const rawIdentifier =
        (req.headers["x-user-address"] as string | undefined) ??
        req.ip ??
        "anonymous";

      const viewerKey = hashViewer(rawIdentifier);
      const bucket = hourBucket(new Date());

      try {
        await grantViewRepo.insert({ grantId, viewerKey, hourBucket: bucket });
      } catch (err: any) {
        // Unique constraint violation means already counted this hour — that's fine
        if (err?.code === "23505" || err?.code === "SQLITE_CONSTRAINT") {
          res.json({
            data: { recorded: false, reason: "Already counted this hour" },
          });
          return;
        }
        throw err;
      }

      res.status(201).json({ data: { recorded: true } });
    } catch (error) {
      next(error);
    }
  });

  /**
   * @openapi
   * /analytics/grants/{id}:
   *   get:
   *     summary: Grant analytics
   *     description: >
   *       Returns view analytics for a specific grant. Access is restricted to
   *       the grant recipient and platform admins. The `period` query parameter
   *       controls how far back the data window extends: `day` = last 24 hours,
   *       `week` = last 7 days, `month` = last 30 days. The response includes a
   *       per-UTC-date breakdown plus a unique-viewer count computed from the
   *       stored anonymised viewer keys.
   *     parameters:
   *       - in: path
   *         name: id
   *         required: true
   *         schema:
   *           type: integer
   *         description: Grant ID
   *       - in: query
   *         name: period
   *         schema:
   *           type: string
   *           enum: [day, week, month]
   *           default: day
   *         description: >
   *           Time window for the analytics. Defaults to `day` when omitted or
   *           when an unrecognised value is supplied.
   *       - in: header
   *         name: x-user-address
   *         required: true
   *         schema:
   *           type: string
   *         description: >
   *           Stellar address of the requester, used for access-control. Must
   *           match the grant recipient or be a platform admin address.
   *     responses:
   *       200:
   *         description: Analytics data for the requested period
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   type: object
   *                   properties:
   *                     grantId:
   *                       type: integer
   *                     period:
   *                       type: string
   *                       enum: [day, week, month]
   *                     totalViews:
   *                       type: integer
   *                     uniqueViewers:
   *                       type: integer
   *                     breakdown:
   *                       type: array
   *                       items:
   *                         type: object
   *                         properties:
   *                           date:
   *                             type: string
   *                             format: date
   *                             example: "2024-01-15"
   *                           count:
   *                             type: integer
   *       400:
   *         description: Invalid grant id
   *       403:
   *         description: Analytics are only accessible to the grant creator or admins
   *       404:
   *         description: Grant not found
   */
  router.get("/grants/:id", async (req, res, next) => {
    try {
      const grantId = Number(req.params.id);
      if (Number.isNaN(grantId)) {
        res.status(400).json({ error: "Invalid grant id" });
        return;
      }

      const grant = await grantRepo.findOne({ where: { id: grantId } });
      if (!grant) {
        res.status(404).json({ error: "Grant not found" });
        return;
      }

      // Authorization: grant recipient or admin
      const requesterAddress = req.headers["x-user-address"] as
        string | undefined;
      const isAdmin =
        requesterAddress && env.adminAddresses.includes(requesterAddress);
      const isRecipient =
        requesterAddress && requesterAddress === grant.recipient;

      if (!isAdmin && !isRecipient) {
        res.status(403).json({
          error: "Analytics are only accessible to the grant creator or admins",
        });
        return;
      }

      const periodQuery = req.query.period;
      const validPeriods: Period[] = ["day", "week", "month"];
      const periodParam = periodQuery === undefined ? "day" : periodQuery;
      if (typeof periodParam !== "string" || !validPeriods.includes(periodParam as Period)) {
        res.status(400).json({ error: "Invalid period; expected day, week, or month" });
        return;
      }
      const period = periodParam as Period;

      const { from: fromQuery, to: toQuery, format: formatQuery } = req.query;
      if (
        (fromQuery !== undefined && typeof fromQuery !== "string") ||
        (toQuery !== undefined && typeof toQuery !== "string") ||
        (formatQuery !== undefined && typeof formatQuery !== "string")
      ) {
        res.status(400).json({ error: "Invalid analytics query parameters" });
        return;
      }

      if ((fromQuery === undefined) !== (toQuery === undefined)) {
        res.status(400).json({ error: "Both from and to dates are required" });
        return;
      }

      const from = fromQuery === undefined ? undefined : new Date(fromQuery);
      const to = toQuery === undefined ? undefined : new Date(toQuery);
      const isValidDate = (value: string, date: Date) =>
        !Number.isNaN(date.getTime()) &&
        (!/^\d{4}-\d{2}-\d{2}$/.test(value) || date.toISOString().slice(0, 10) === value);
      if (
        (from && !isValidDate(fromQuery as string, from)) ||
        (to && !isValidDate(toQuery as string, to)) ||
        (from && to && from > to)
      ) {
        res.status(400).json({ error: "Invalid date range" });
        return;
      }

      const format = formatQuery ?? "json";
      if (format !== "json" && format !== "csv") {
        res.status(400).json({ error: "Invalid format; expected json or csv" });
        return;
      }

      const daysBack = period === "day" ? 1 : period === "week" ? 7 : 30;
      const since = from ?? new Date(Date.now() - daysBack * 24 * 60 * 60 * 1000);
      const toExclusive = to && /^\d{4}-\d{2}-\d{2}$/.test(toQuery as string)
        ? new Date(to.getTime() + 24 * 60 * 60 * 1000)
        : undefined;

      const query = grantViewRepo
        .createQueryBuilder("gv")
        .where("gv.grantId = :grantId", { grantId })
        .andWhere("gv.createdAt >= :since", { since });
      if (toExclusive) {
        query.andWhere("gv.createdAt < :to", { to: toExclusive });
      } else if (to) {
        query.andWhere("gv.createdAt <= :to", { to });
      }
      const views = await query.getMany();

      // Aggregate by UTC date
      const byDate: Record<string, number> = {};
      for (const v of views) {
        const day = v.createdAt.toISOString().slice(0, 10);
        byDate[day] = (byDate[day] ?? 0) + 1;
      }

      const breakdown = Object.entries(byDate)
        .sort(([a], [b]) => a.localeCompare(b))
        .map(([date, count]) => ({ date, count }));

      const totalViews = views.length;
      const uniqueViewers = new Set(views.map(v => v.viewerKey)).size;
      if (format === "csv") {
        const csv = ["date,count", ...breakdown.map(({ date, count }) => `${date},${count}`)].join("\n");
        res.type("text/csv").attachment(`grant-${grantId}-analytics.csv`).send(csv);
        return;
      }

      res.json({ data: { grantId, period, totalViews, uniqueViewers, breakdown } });
    } catch (error) {
      next(error);
    }
  });

  router.get("/grants/:id/export.csv", async (req, res, next) => {
    try {
      const grantId = Number(req.params.id);
      if (!Number.isInteger(grantId) || grantId < 1) { res.status(400).json({ error: "Invalid grant id" }); return; }
      const grant = await grantRepo.findOne({ where: { id: grantId } });
      const requester = req.headers["x-user-address"] as string | undefined;
      if (!grant) { res.status(404).json({ error: "Grant not found" }); return; }
      if (!requester || (requester !== grant.recipient && !env.adminAddresses.includes(requester))) { res.status(403).json({ error: "Analytics are only accessible to the grant creator or admins" }); return; }
      const since = req.query.from ? new Date(String(req.query.from)) : new Date(0);
      const until = req.query.to ? new Date(String(req.query.to)) : new Date();
      if (Number.isNaN(since.getTime()) || Number.isNaN(until.getTime()) || since > until) { res.status(400).json({ error: "from and to must be valid dates with from <= to" }); return; }
      const views = await grantViewRepo.createQueryBuilder("gv").where("gv.grantId = :grantId", { grantId }).andWhere("gv.createdAt >= :since AND gv.createdAt <= :until", { since, until }).orderBy("gv.createdAt", "ASC").getMany();
      const csv = ["grant_id,created_at,viewer_hash", ...views.map((v) => `${v.grantId},${v.createdAt.toISOString()},${v.viewerKey}`)].join("\n") + "\n";
      res.type("text/csv").set("Content-Disposition", `attachment; filename=grant-${grantId}-analytics.csv`).send(csv);
    } catch (error) { next(error); }
  });

  return router;
};
