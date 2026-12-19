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

  /**
   * @openapi
   * /events:
   *   get:
   *     summary: SSE activity stream
   *     description: >
   *       Opens a Server-Sent Events stream that pushes grant and milestone
   *       activity in real time. The browser connects with the native
   *       `EventSource` API — no Socket.io client required.
   *
   *       The endpoint polls the Activity table every 5 seconds and emits only
   *       events of the following types: `grant_created`, `grant_funded`,
   *       `grant_completed`, `milestone_submitted`, `milestone_approved`,
   *       `milestone_reactivated`.
   *
   *       Resume support: pass the `Last-Event-ID` request header (the last
   *       `id:` field received) to replay missed events on reconnect.
   *
   *       Connection cap: at most 5 concurrent SSE connections per IP address.
   *       Additional connections are rejected with HTTP 429.
   *     parameters:
   *       - in: query
   *         name: grantId
   *         schema:
   *           type: integer
   *         required: false
   *         description: >
   *           When supplied, the stream is filtered to activity rows whose
   *           `entityType` is `grant` and `entityId` matches this value.
   *       - in: header
   *         name: Last-Event-ID
   *         schema:
   *           type: integer
   *         required: false
   *         description: >
   *           Activity row ID to resume from. The stream will only emit events
   *           with an id strictly greater than this value.
   *     responses:
   *       200:
   *         description: SSE stream established
   *         content:
   *           text/event-stream:
   *             schema:
   *               type: string
   *             example: |
   *               event: connected
   *               data: {}
   *
   *               id: 42
   *               event: grant_created
   *               data: {"grantId":1,"type":"grant_created","actorAddress":"GABC...","timestamp":"2024-01-01T00:00:00.000Z","data":{}}
   *
   *               event: ping
   *               data: {}
   *       429:
   *         description: Too many SSE connections from this IP
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 error:
   *                   type: string
   *                   example: Too many SSE connections from this IP
   *                 limit:
   *                   type: integer
   *                   example: 5
   */
  /**
   * @openapi
   * /events/replay:
   *   post:
   *     summary: Re-index on-chain events from a ledger range (admin only)
   *     description: >
   *       Replays Soroban events from `fromLedger` to `toLedger` without
   *       advancing the normal reconciliation checkpoint. Useful for
   *       backfilling gaps caused by missed polling windows.
   *     requestBody:
   *       required: true
   *       content:
   *         application/json:
   *           schema:
   *             type: object
   *             required: [fromLedger]
   *             properties:
   *               fromLedger:
   *                 type: integer
   *                 minimum: 0
   *               toLedger:
   *                 type: integer
   *                 minimum: 0
   *     responses:
   *       200:
   *         description: Replay completed
   *       400:
   *         description: Validation error (negative ledger, inverted range)
   *       401:
   *         description: Missing or invalid admin authentication
   *       403:
   *         description: Address is not an authorised admin
   */
  const replayHandlers: RequestHandler[] = [];
  if (options.adminMiddleware) {
    replayHandlers.push(options.adminMiddleware);
  }
  replayHandlers.push(validateBody(replayBodySchema));
  replayHandlers.push(async (req: Request, res: Response, next) => {
    try {
      const { fromLedger, toLedger } = (req as any).validatedBody as {
        fromLedger: number;
        toLedger?: number;
      };

      if (!options.replayEvents) {
        res.status(503).json({ error: "Replay not configured" });
        return;
      }

      const result = await options.replayEvents(fromLedger, toLedger);
      res.json({ ok: true, data: result });
    } catch (err) {
      next(err);
    }
  });
  router.post("/replay", ...replayHandlers);

  router.get("/", async (req: Request, res: Response, next) => {
    // Validate query params before doing anything else so invalid inputs
    // return 400 rather than falling through to the SSE connection check.
    const queryResult = eventsQuerySchema.safeParse(req.query);
    if (!queryResult.success) {
      const details = queryResult.error.issues.map((i) => ({
        path: i.path.join("."),
        message: i.message,
      }));
      res.status(400).json({ error: "Validation failed", details });
      return;
    }
    const query = queryResult.data as EventsQuery;

    // ── Paginated JSON history ────────────────────────────────────────────────
    // When `page` is supplied the caller wants a JSON snapshot, not an SSE stream.
    if (query.page !== undefined) {
      try {
        const { page, limit: rawLimit, grantId } = query;
        const { page: normPage, limit } = normalizePagination(page, rawLimit);
        const offset = getPaginationOffset(normPage, limit);

        const where: Record<string, unknown> = {
          type: In(Array.from(STREAMED_TYPES)),
        };
        if (grantId !== undefined) {
          where.entityId = grantId;
          where.entityType = "grant";
        }

        const [rows, total] = await activityRepo.findAndCount({
          where,
          order: { id: "DESC" },
          skip: offset,
          take: limit,
        });

        const meta = calculatePaginationMeta(total, normPage, limit);
        const data = rows.map((event) => ({
          id: event.id,
          grantId: event.entityId,
          type: event.type,
          actorAddress: event.actorAddress,
          timestamp: event.timestamp,
          data: event.data,
        }));

        res.json({ data, meta });
      } catch (err) {
        next(err);
      }
      return;
    }

    // ── SSE stream ────────────────────────────────────────────────────────────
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

          res.write(
            `id: ${event.id}\nevent: ${event.type}\ndata: ${payload}\n\n`,
          );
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
