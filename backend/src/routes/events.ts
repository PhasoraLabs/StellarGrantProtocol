/**
 * SSE Events Streaming Endpoint
 *
 * GET /events           — stream all grant-activity events
 * GET /events?grantId=1 — stream events filtered to a specific grant
 * GET /events?page=1&limit=20[&grantId=1]
 *                       — paginated JSON history of the same events (no stream)
 *
 * Browsers consume this via the native EventSource API without needing the
 * Socket.io client library. The endpoint uses long-polling against the
 * Activity table every 5 seconds and supports Last-Event-ID resumption.
 */

import { Router, Request, Response, RequestHandler } from "express";
import { Repository, MoreThan, In } from "typeorm";
import { z } from "zod";
import { Activity, ActivityType } from "../entities/Activity";
import { metricsService } from "../services/metrics-service";
import { validateBody, validateQuery } from "../middlewares/validation-middleware";
import type { ReconciliationResult } from "../services/reconciliation-service";
import {
  MAX_LIMIT,
  MAX_PAGE,
  MIN_LIMIT,
  calculatePaginationMeta,
  getPaginationOffset,
  normalizePagination,
} from "../utils/pagination";

// Activity types that are surfaced over SSE (grant/milestone/dispute events only)
const STREAMED_TYPES = new Set<ActivityType>([
  "grant_created",
  "grant_funded",
  "grant_completed",
  "milestone_submitted",
  "milestone_approved",
  "milestone_reactivated",
]);

// Per-IP connection tracking for the 5-connections-per-IP cap
const connectionsByIp = new Map<string, number>();

const CONNECTION_LIMIT_PER_IP = 5;
const POLL_INTERVAL_MS = 5_000;
const KEEPALIVE_INTERVAL_MS = 25_000;

const replayBodySchema = z
  .object({
    fromLedger: z.number().int().nonnegative(),
    toLedger: z.number().int().nonnegative().optional(),
  })
  .refine((body) => body.toLedger === undefined || body.toLedger >= body.fromLedger, {
    message: "toLedger must be greater than or equal to fromLedger",
    path: ["toLedger"],
  });

const eventsQuerySchema = z.object({
  grantId: z.coerce.number().int().positive().optional(),
  page: z.coerce.number().int().min(1).max(MAX_PAGE).optional(),
  limit: z.coerce.number().int().min(MIN_LIMIT).max(MAX_LIMIT).optional(),
});

type EventsQuery = z.infer<typeof eventsQuerySchema>;

export interface EventsRouterOptions {
  /** Applied to POST /events/replay so re-indexing remains admin-only. */
  adminMiddleware?: RequestHandler;
  /** Re-indexes on-chain activity from the supplied ledger sequence. */
  replayEvents?: (
    fromLedger: number,
    toLedger?: number,
  ) => Promise<ReconciliationResult>;
}

function getIp(req: Request): string {
  return req.ip ?? "unknown";
}

function incrementConnections(ip: string): boolean {
  const current = connectionsByIp.get(ip) ?? 0;
  if (current >= CONNECTION_LIMIT_PER_IP) return false;
  connectionsByIp.set(ip, current + 1);
  return true;
}

function decrementConnections(ip: string): void {
  const current = connectionsByIp.get(ip) ?? 0;
  if (current <= 1) {
    connectionsByIp.delete(ip);
  } else {
    connectionsByIp.set(ip, current - 1);
  }
}

export const buildEventsRouter = (
  activityRepo: Repository<Activity>,
  options: EventsRouterOptions = {},
) => {
  const router = Router();

  const requireAdmin: RequestHandler = options.adminMiddleware ?? ((_req, res) => {
    res.status(503).json({ error: "Admin authentication is not configured" });
  });

  /**
   * POST /events/replay — admin-only re-index from a ledger sequence.
   * Useful after an indexer outage when activity is missing for a range.
   */
  router.post(
    "/replay",
    requireAdmin,
    validateBody(replayBodySchema),
    async (req, res, next) => {
      try {
        if (!options.replayEvents) {
          res.status(503).json({ error: "Event replay is not available" });
          return;
        }

        const { fromLedger, toLedger } = (req as any).validatedBody;
        const result = await options.replayEvents(fromLedger, toLedger);

        res.json({ ok: true, data: result });
      } catch (error) {
        next(error);
      }
    },
  );

  router.get("/", validateQuery(eventsQuerySchema), async (req: Request, res: Response, next) => {
    const query = (req as Request & { validatedQuery: EventsQuery }).validatedQuery;

    // Paginated JSON history: requested explicitly via ?page= and/or ?limit=
    if (query.page !== undefined || query.limit !== undefined) {
      try {
        const { page, limit } = normalizePagination(query.page, query.limit);
        const where: Record<string, unknown> = { type: In([...STREAMED_TYPES]) };
        if (query.grantId !== undefined) {
          where.entityId = query.grantId;
          where.entityType = "grant";
        }

        const [events, total] = await activityRepo.findAndCount({
          where,
          order: { id: "DESC" },
          skip: getPaginationOffset(page, limit),
          take: limit,
        });

        res.json({
          data: events.map((event) => ({
            id: event.id,
            grantId: event.entityId,
            type: event.type,
            actorAddress: event.actorAddress,
            timestamp: event.timestamp,
            data: event.data,
          })),
          meta: calculatePaginationMeta(total, page, limit),
        });
      } catch (error) {
        next(error);
      }
      return;
    }

    const ip = getIp(req);

    if (!incrementConnections(ip)) {
      res.status(429).json({
        error: "Too many SSE connections from this IP",
        limit: CONNECTION_LIMIT_PER_IP,
      });
      return;
    }

    metricsService.incrementSseConnections();

    // Optional grantId filter (validated by eventsQuerySchema)
    const grantId = query.grantId ?? null;

    // Resume from Last-Event-ID if the browser reconnects
    const lastEventIdHeader = req.headers["last-event-id"];
    let lastEventId = lastEventIdHeader
      ? parseInt(String(lastEventIdHeader), 10)
      : 0;

    // Set SSE response headers
    res.setHeader("Content-Type", "text/event-stream");
    res.setHeader("Cache-Control", "no-cache");
    res.setHeader("Connection", "keep-alive");
    res.setHeader("X-Accel-Buffering", "no");
    res.flushHeaders();

    // Initial connected heartbeat
    res.write("event: connected\ndata: {}\n\n");

    // Keepalive ping — prevents proxy/load-balancer idle timeouts
    const keepalive = setInterval(() => {
      if (!res.writableEnded) {
        res.write("event: ping\ndata: {}\n\n");
      }
    }, KEEPALIVE_INTERVAL_MS);

    // Poll for new Activity rows every 5 seconds
    const poll = setInterval(async () => {
      if (res.writableEnded) return;

      try {
        const where: Record<string, unknown> = {
          id: MoreThan(lastEventId),
        };
        if (grantId !== null) {
          where.entityId = grantId;
          where.entityType = "grant";
        }

        const events = await activityRepo.find({
          where,
          order: { id: "ASC" },
          take: 50,
        });

        for (const event of events) {
          // Only surface the streamed subset of activity types
          if (!STREAMED_TYPES.has(event.type)) {
            lastEventId = Math.max(lastEventId, event.id);
            continue;
          }

          const payload = JSON.stringify({
            grantId: event.entityId,
            type: event.type,
            actorAddress: event.actorAddress,
            timestamp: event.timestamp,
            data: event.data,
          });

          res.write(`id: ${event.id}\nevent: ${event.type}\ndata: ${payload}\n\n`);
          lastEventId = event.id;
        }
      } catch (err) {
        // Log but do not crash the stream — transient DB errors should not
        // terminate the client connection.
        const message = err instanceof Error ? err.message : String(err);
        console.error("[events-sse] poll error", message);
      }
    }, POLL_INTERVAL_MS);

    // Cleanup on client disconnect
    req.on("close", () => {
      clearInterval(keepalive);
      clearInterval(poll);
      decrementConnections(ip);
      metricsService.decrementSseConnections();
    });
  });

  return router;
};
