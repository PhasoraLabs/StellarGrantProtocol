import { Router, RequestHandler } from "express";
import { Repository } from "typeorm";
import { User } from "../entities/User";
import { WebhookSubscription } from "../entities/WebhookSubscription";
import {
  WebhookDispatcher,
  WebhookPayload,
} from "../services/webhook-dispatcher";
import {
  validateBody,
  validateParams,
  validateRequest,
} from "../middlewares/validation-middleware";
import {
  webhookSubscriptionCreateSchema,
  webhookSubscriptionUpdateSchema,
  webhookTestSchema,
  idParamSchema,
} from "../schemas";
import {
  createRbacMiddleware,
  AuthenticatedRequest,
} from "../middlewares/rbac-middleware";
import { RbacService } from "../services/rbac-service";
import { Permission } from "../config/rbac";
import { assertSafeWebhookUrl } from "../utils/ssrf-guard";

export const buildWebhooksRouter = (
  userRepo: Repository<User>,
  subscriptionRepo: Repository<WebhookSubscription>,
  webhookDispatcher: WebhookDispatcher,
  rbacService: RbacService,
  /**
   * Signature-verified auth middleware (required — not optional).
   * Must set `req.user.stellarAddress` before any route handler runs.
   */
  signedUserAuth: RequestHandler,
) => {
  const router = Router();
  const { requirePermission } = createRbacMiddleware(rbacService);

  /**
   * Helper to get or create user by address.
   * Only called after `signedUserAuth` has already verified the identity.
   */
  async function getOrCreateUser(stellarAddress: string): Promise<User> {
    let user = await userRepo.findOne({ where: { stellarAddress } });
    if (!user) {
      user = userRepo.create({
        stellarAddress,
        email: `${stellarAddress}@placeholder.stellar`,
        notifyMilestoneApproved: true,
        notifyMilestoneSubmitted: true,
      });
      await userRepo.save(user);
    }
    return user;
  }

  /**
   * Resolve the caller's Stellar address from the *verified* `req.user` object
   * only.  We never fall back to spoofable headers.
   */
  function getCallerAddress(req: AuthenticatedRequest): string {
    const address = req.user?.stellarAddress;
    if (!address) {
      // This should never happen when signedUserAuth is applied correctly, but
      // fail closed just in case.
      throw new Error("Authentication required");
    }
    return address;
  }

  // Apply signature-verified auth to every route in this router.
  // Routes that need a different auth level (admin) override it below.
  router.use(signedUserAuth);

  // ---------------------------------------------------------------------------
  // CRUD endpoints
  // ---------------------------------------------------------------------------

  /**
   * @openapi
   * components:
   *   schemas:
   *     WebhookEventType:
   *       type: string
   *       enum:
   *         - grant.created
   *         - grant.updated
   *         - grant.status_changed
   *         - milestone.submitted
   *         - milestone.approved
   *         - milestone.rejected
   *         - contributor.blacklisted
   *         - contributor.reputation_changed
   *         - fee.collected
   *         - community.created
   *         - community.updated
   *         - watchlist.added
   *         - watchlist.removed
   *         - "*"
   *     WebhookSubscription:
   *       type: object
   *       properties:
   *         id: { type: integer }
   *         targetUrl: { type: string, format: uri, maxLength: 2048 }
   *         events:
   *           type: array
   *           items:
   *             $ref: '#/components/schemas/WebhookEventType'
   *         isActive: { type: boolean }
   *         failureCount: { type: integer }
   *         maxRetries: { type: integer }
   *         communityId: { type: integer, nullable: true }
   *         createdAt: { type: string, format: date-time }
   *         updatedAt: { type: string, format: date-time }
   *     WebhookDeliveryLog:
   *       type: object
   *       properties:
   *         id: { type: integer }
   *         subscriptionId: { type: integer }
   *         eventType: { type: string }
   *         payload: { type: object }
   *         payloadSignature:
   *           type: string
   *           description: Hex-encoded HMAC-SHA256 signature of the JSON payload.
   *         status:
   *           type: string
   *           enum: [pending, delivered, failed, retrying, exhausted]
   *         attemptCount: { type: integer }
   *         httpStatusCode: { type: integer, nullable: true }
   *         responseBody: { type: string, nullable: true }
   *         errorMessage: { type: string, nullable: true }
   *         nextRetryAt: { type: string, format: date-time, nullable: true }
   *         createdAt: { type: string, format: date-time }
   *         updatedAt: { type: string, format: date-time }
   *     WebhookSignatureHeaders:
   *       type: object
   *       description: >
   *         Headers included on outbound webhook HTTP POST requests so receivers
   *         can verify authenticity via HMAC-SHA256 using the subscription secretKey.
   *       properties:
   *         X-Webhook-Signature:
   *           type: string
   *           description: HMAC-SHA256 digest prefixed with "sha256=" (e.g. sha256=<hex>).
   *         X-Webhook-Event:
   *           type: string
   *           description: Name of the emitted webhook event.
   *         X-Webhook-Id:
   *           type: string
   *           description: Delivery log identifier (omitted on /webhooks/test).
   *         X-Webhook-Timestamp:
   *           type: string
   *           format: date-time
   *           description: ISO-8601 timestamp when the webhook payload was generated.
   * /webhooks:
   *   get:
   *     tags:
   *       - Webhooks
   *     summary: List webhook subscriptions
   *     description: Lists all webhook subscriptions owned by the authenticated wallet. Secret keys are omitted from responses.
   *     parameters:
   *       - in: header
   *         name: x-stellar-address
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-signature
   *         required: true
   *         schema: { type: string, format: byte }
   *       - in: header
   *         name: x-stellar-nonce
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-timestamp
   *         required: true
   *         schema: { type: integer }
   *         description: Unix timestamp in milliseconds.
   *     responses:
   *       200:
   *         description: List of webhook subscriptions
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   type: array
   *                   items:
   *                     $ref: '#/components/schemas/WebhookSubscription'
   *       401:
   *         description: Missing or invalid signed authentication
   *       500:
   *         description: Failed to list webhook subscriptions
   */
  router.get("/", async (req: AuthenticatedRequest, res, next) => {
    try {
      const address = getCallerAddress(req);
      const user = await getOrCreateUser(address);

      const subscriptions = await subscriptionRepo.find({
        where: { createdBy: user.id },
        order: { createdAt: "DESC" },
      });

      // Do not return secret keys in the list
      const sanitized = subscriptions.map((sub) => ({
        id: sub.id,
        targetUrl: sub.targetUrl,
        events: sub.events,
        isActive: sub.isActive,
        failureCount: sub.failureCount,
        maxRetries: sub.maxRetries,
        communityId: sub.communityId,
        createdAt: sub.createdAt,
        updatedAt: sub.updatedAt,
      }));

      res.json({ data: sanitized });
    } catch (error) {
      next(error);
    }
  });

  /**
   * @openapi
   * /webhooks:
   *   post:
   *     tags:
   *       - Webhooks
   *     summary: Register a webhook subscription
   *     description: >
   *       Creates a new HTTPS webhook subscription for the authenticated wallet.
   *       The target URL is validated against SSRF rules. Outbound deliveries
   *       include `X-Webhook-Signature` (`sha256=<hmac>`), `X-Webhook-Event`,
   *       `X-Webhook-Id`, and `X-Webhook-Timestamp` verification headers.
   *     parameters:
   *       - in: header
   *         name: x-stellar-address
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-signature
   *         required: true
   *         schema: { type: string, format: byte }
   *       - in: header
   *         name: x-stellar-nonce
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-timestamp
   *         required: true
   *         schema: { type: integer }
   *         description: Unix timestamp in milliseconds.
   *     requestBody:
   *       required: true
   *       content:
   *         application/json:
   *           schema:
   *             type: object
   *             required: [targetUrl, secretKey, events]
   *             properties:
   *               targetUrl:
   *                 type: string
   *                 format: uri
   *                 maxLength: 2048
   *                 description: Must use HTTPS and resolve to a public IP address.
   *               secretKey:
   *                 type: string
   *                 minLength: 16
   *                 maxLength: 255
   *                 description: Shared secret used to compute the X-Webhook-Signature HMAC-SHA256 header.
   *               events:
   *                 type: array
   *                 minItems: 1
   *                 maxItems: 20
   *                 items:
   *                   $ref: '#/components/schemas/WebhookEventType'
   *               communityId:
   *                 type: integer
   *                 minimum: 1
   *     responses:
   *       201:
   *         description: Webhook subscription created
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   type: object
   *                   properties:
   *                     id: { type: integer }
   *                     targetUrl: { type: string, format: uri }
   *                     events:
   *                       type: array
   *                       items:
   *                         $ref: '#/components/schemas/WebhookEventType'
   *                     isActive: { type: boolean }
   *                     createdAt: { type: string, format: date-time }
   *       400:
   *         description: Invalid request body
   *       401:
   *         description: Missing or invalid signed authentication
   *       422:
   *         description: Target URL rejected by HTTPS or SSRF validation
   *       500:
   *         description: Failed to create webhook subscription
   */
  router.post(
    "/",
    validateBody(webhookSubscriptionCreateSchema),
    async (req: AuthenticatedRequest, res, next) => {
      try {
        const address = getCallerAddress(req);
        const body = (req as any).validatedBody;

        // SSRF guard — validate the target URL resolves to a public address.
        await assertSafeWebhookUrl(body.targetUrl);

        const user = await getOrCreateUser(address);

        const subscription = subscriptionRepo.create({
          targetUrl: body.targetUrl,
          secretKey: body.secretKey,
          events: body.events,
          createdBy: user.id,
          communityId: body.communityId ?? null,
          ownerAddress: address,
          isActive: true,
          failureCount: 0,
          maxRetries: 5,
        });

        const saved = await subscriptionRepo.save(subscription);

        res.status(201).json({
          data: {
            id: saved.id,
            targetUrl: saved.targetUrl,
            events: saved.events,
            isActive: saved.isActive,
            createdAt: saved.createdAt,
          },
        });
      } catch (error: any) {
        if (
          error.message?.includes("HTTPS") ||
          error.message?.includes("private") ||
          error.message?.includes("Invalid URL")
        ) {
          res.status(422).json({ error: error.message });
          return;
        }
        next(error);
      }
    },
  );

  /**
   * @openapi
   * /webhooks/{id}:
   *   get:
   *     tags:
   *       - Webhooks
   *     summary: Get a webhook subscription
   *     description: Returns a single webhook subscription owned by the authenticated wallet.
   *     parameters:
   *       - in: path
   *         name: id
   *         required: true
   *         schema: { type: integer, minimum: 1 }
   *       - in: header
   *         name: x-stellar-address
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-signature
   *         required: true
   *         schema: { type: string, format: byte }
   *       - in: header
   *         name: x-stellar-nonce
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-timestamp
   *         required: true
   *         schema: { type: integer }
   *     responses:
   *       200:
   *         description: Webhook subscription details
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   $ref: '#/components/schemas/WebhookSubscription'
   *       400:
   *         description: Invalid subscription ID
   *       401:
   *         description: Missing or invalid signed authentication
   *       404:
   *         description: Subscription not found
   *       500:
   *         description: Failed to retrieve subscription
   */
  router.get(
    "/:id",
    validateParams(idParamSchema),
    async (req: AuthenticatedRequest, res, next) => {
      try {
        const { id } = (req as any).validatedParams;
        const address = getCallerAddress(req);
        const user = await getOrCreateUser(address);

        const subscription = await subscriptionRepo.findOne({
          where: { id, createdBy: user.id },
        });

        if (!subscription) {
          res.status(404).json({ error: "Subscription not found" });
          return;
        }

        res.json({
          data: {
            id: subscription.id,
            targetUrl: subscription.targetUrl,
            events: subscription.events,
            isActive: subscription.isActive,
            failureCount: subscription.failureCount,
            maxRetries: subscription.maxRetries,
            communityId: subscription.communityId,
            createdAt: subscription.createdAt,
            updatedAt: subscription.updatedAt,
          },
        });
      } catch (error) {
        next(error);
      }
    },
  );

  /**
   * @openapi
   * /webhooks/{id}:
   *   patch:
   *     tags:
   *       - Webhooks
   *     summary: Update a webhook subscription
   *     description: Updates targetUrl, secretKey, subscribed events, or active state for an owned webhook subscription.
   *     parameters:
   *       - in: path
   *         name: id
   *         required: true
   *         schema: { type: integer, minimum: 1 }
   *       - in: header
   *         name: x-stellar-address
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-signature
   *         required: true
   *         schema: { type: string, format: byte }
   *       - in: header
   *         name: x-stellar-nonce
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-timestamp
   *         required: true
   *         schema: { type: integer }
   *     requestBody:
   *       required: true
   *       content:
   *         application/json:
   *           schema:
   *             type: object
   *             properties:
   *               targetUrl: { type: string, format: uri, maxLength: 2048 }
   *               secretKey: { type: string, minLength: 16, maxLength: 255 }
   *               events:
   *                 type: array
   *                 minItems: 1
   *                 maxItems: 20
   *                 items:
   *                   $ref: '#/components/schemas/WebhookEventType'
   *               isActive: { type: boolean }
   *     responses:
   *       200:
   *         description: Updated webhook subscription
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   type: object
   *                   properties:
   *                     id: { type: integer }
   *                     targetUrl: { type: string, format: uri }
   *                     events:
   *                       type: array
   *                       items:
   *                         $ref: '#/components/schemas/WebhookEventType'
   *                     isActive: { type: boolean }
   *                     updatedAt: { type: string, format: date-time }
   *       400:
   *         description: Invalid subscription ID or request body
   *       401:
   *         description: Missing or invalid signed authentication
   *       404:
   *         description: Subscription not found
   *       422:
   *         description: Target URL rejected by HTTPS or SSRF validation
   *       500:
   *         description: Failed to update subscription
   */
  router.patch(
    "/:id",
    validateRequest({
      params: idParamSchema,
      body: webhookSubscriptionUpdateSchema,
    }),
    async (req: AuthenticatedRequest, res, next) => {
      try {
        const { id } = (req as any).validatedParams;
        const address = getCallerAddress(req);
        const user = await getOrCreateUser(address);
        const body = (req as any).validatedBody;

        // SSRF guard — validate any new target URL.
        if (body.targetUrl !== undefined) {
          await assertSafeWebhookUrl(body.targetUrl);
        }

        const subscription = await subscriptionRepo.findOne({
          where: { id, createdBy: user.id },
        });

        if (!subscription) {
          res.status(404).json({ error: "Subscription not found" });
          return;
        }

        if (body.targetUrl !== undefined)
          subscription.targetUrl = body.targetUrl;
        if (body.secretKey !== undefined)
          subscription.secretKey = body.secretKey;
        if (body.events !== undefined) subscription.events = body.events;
        if (body.isActive !== undefined) subscription.isActive = body.isActive;

        const saved = await subscriptionRepo.save(subscription);

        res.json({
          data: {
            id: saved.id,
            targetUrl: saved.targetUrl,
            events: saved.events,
            isActive: saved.isActive,
            updatedAt: saved.updatedAt,
          },
        });
      } catch (error: any) {
        if (
          error.message?.includes("HTTPS") ||
          error.message?.includes("private") ||
          error.message?.includes("Invalid URL")
        ) {
          res.status(422).json({ error: error.message });
          return;
        }
        next(error);
      }
    },
  );

  /**
   * @openapi
   * /webhooks/{id}:
   *   delete:
   *     tags:
   *       - Webhooks
   *     summary: Delete a webhook subscription
   *     description: Deletes an owned webhook subscription and its associated delivery logs.
   *     parameters:
   *       - in: path
   *         name: id
   *         required: true
   *         schema: { type: integer, minimum: 1 }
   *       - in: header
   *         name: x-stellar-address
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-signature
   *         required: true
   *         schema: { type: string, format: byte }
   *       - in: header
   *         name: x-stellar-nonce
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-timestamp
   *         required: true
   *         schema: { type: integer }
   *     responses:
   *       200:
   *         description: Subscription deleted
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 ok: { type: boolean, example: true }
   *       400:
   *         description: Invalid subscription ID
   *       401:
   *         description: Missing or invalid signed authentication
   *       404:
   *         description: Subscription not found
   *       500:
   *         description: Failed to delete subscription
   */
  router.delete(
    "/:id",
    validateParams(idParamSchema),
    async (req: AuthenticatedRequest, res, next) => {
      try {
        const { id } = (req as any).validatedParams;
        const address = getCallerAddress(req);
        const user = await getOrCreateUser(address);

        const result = await subscriptionRepo.delete({
          id,
          createdBy: user.id,
        });

        if (result.affected === 0) {
          res.status(404).json({ error: "Subscription not found" });
          return;
        }

        res.json({ ok: true });
      } catch (error) {
        next(error);
      }
    },
  );

  // ---------------------------------------------------------------------------
  // Delivery logs
  // ---------------------------------------------------------------------------

  /**
   * @openapi
   * /webhooks/{id}/logs:
   *   get:
   *     tags:
   *       - Webhooks
   *     summary: Get webhook delivery logs
   *     description: >
   *       Returns paginated delivery logs for an owned webhook subscription,
   *       including HMAC payload signatures, HTTP status codes, and retry state.
   *     parameters:
   *       - in: path
   *         name: id
   *         required: true
   *         schema: { type: integer, minimum: 1 }
   *       - in: query
   *         name: page
   *         required: false
   *         schema: { type: integer, minimum: 1, default: 1 }
   *         description: 1-based page number.
   *       - in: query
   *         name: limit
   *         required: false
   *         schema: { type: integer, minimum: 1, maximum: 100, default: 20 }
   *         description: Number of delivery logs per page (max 100).
   *       - in: header
   *         name: x-stellar-address
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-signature
   *         required: true
   *         schema: { type: string, format: byte }
   *       - in: header
   *         name: x-stellar-nonce
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-timestamp
   *         required: true
   *         schema: { type: integer }
   *     responses:
   *       200:
   *         description: Paginated webhook delivery logs
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   type: array
   *                   items:
   *                     $ref: '#/components/schemas/WebhookDeliveryLog'
   *                 pagination:
   *                   type: object
   *                   properties:
   *                     page: { type: integer }
   *                     limit: { type: integer }
   *                     total: { type: integer }
   *                     pages: { type: integer }
   *       400:
   *         description: Invalid subscription ID
   *       401:
   *         description: Missing or invalid signed authentication
   *       404:
   *         description: Subscription not found
   *       500:
   *         description: Failed to retrieve delivery logs
   */
  router.get(
    "/:id/logs",
    validateParams(idParamSchema),
    async (req: AuthenticatedRequest, res, next) => {
      try {
        const { id } = (req as any).validatedParams;
        const address = getCallerAddress(req);
        const user = await getOrCreateUser(address);

        const subscription = await subscriptionRepo.findOne({
          where: { id, createdBy: user.id },
        });

        if (!subscription) {
          res.status(404).json({ error: "Subscription not found" });
          return;
        }

        const page = Math.max(1, Number(req.query.page ?? "1"));
        const limit = Math.min(
          100,
          Math.max(1, Number(req.query.limit ?? "20")),
        );
        const offset = (page - 1) * limit;

        const { logs, total } = await webhookDispatcher.getDeliveryLogs(
          id,
          limit,
          offset,
        );

        res.json({
          data: logs,
          pagination: { page, limit, total, pages: Math.ceil(total / limit) },
        });
      } catch (error) {
        next(error);
      }
    },
  );

  // ---------------------------------------------------------------------------
  // Test endpoint
  // ---------------------------------------------------------------------------

  /**
   * @openapi
   * /webhooks/test:
   *   post:
   *     tags:
   *       - Webhooks
   *     summary: Send a test webhook event
   *     description: >
   *       Dispatches a synthetic test event to the target URL without persisting
   *       a subscription. Signs the JSON payload with HMAC-SHA256 and includes
   *       `X-Webhook-Signature` (`sha256=<hex>`), `X-Webhook-Event`,
   *       `X-Webhook-Timestamp`, and `User-Agent` headers.
   *     parameters:
   *       - in: header
   *         name: x-stellar-address
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-signature
   *         required: true
   *         schema: { type: string, format: byte }
   *       - in: header
   *         name: x-stellar-nonce
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-timestamp
   *         required: true
   *         schema: { type: integer }
   *     requestBody:
   *       required: true
   *       content:
   *         application/json:
   *           schema:
   *             type: object
   *             required: [targetUrl, secretKey, event]
   *             properties:
   *               targetUrl: { type: string, format: uri, maxLength: 2048 }
   *               secretKey: { type: string, minLength: 16, maxLength: 255 }
   *               event:
   *                 $ref: '#/components/schemas/WebhookEventType'
   *     responses:
   *       200:
   *         description: Test delivery completed
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 ok: { type: boolean }
   *                 statusCode: { type: integer }
   *                 headers:
   *                   type: object
   *                   additionalProperties: { type: string }
   *                 body: { type: string }
   *                 sentPayload:
   *                   type: object
   *                   properties:
   *                     event: { type: string }
   *                     timestamp: { type: string, format: date-time }
   *                     data: { type: object }
   *                 sentSignature:
   *                   type: string
   *                   description: Raw hex HMAC-SHA256 signature sent in X-Webhook-Signature (prefixed with sha256=).
   *       400:
   *         description: Invalid request body
   *       401:
   *         description: Missing or invalid signed authentication
   *       422:
   *         description: Target URL rejected by HTTPS or SSRF validation
   *       502:
   *         description: Failed to reach target URL
   */
  router.post(
    "/test",
    validateBody(webhookTestSchema),
    async (req: AuthenticatedRequest, res, next) => {
      try {
        const body = (req as any).validatedBody;

        // SSRF guard — must pass before we ever open a connection.
        await assertSafeWebhookUrl(body.targetUrl);

        const payload: WebhookPayload = {
          event: body.event,
          timestamp: new Date().toISOString(),
          data: { message: "This is a test event from StellarGrant" },
        };

        const signature = WebhookDispatcher.signPayload(
          payload,
          body.secretKey,
        );

        const controller = new AbortController();
        const timeout = setTimeout(() => controller.abort(), 30000);

        const response = await fetch(body.targetUrl, {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            "X-Webhook-Signature": `sha256=${signature}`,
            "X-Webhook-Event": body.event,
            "X-Webhook-Timestamp": payload.timestamp,
            "User-Agent": "StellarGrant-Webhook/1.0",
          },
          body: JSON.stringify(payload),
          signal: controller.signal,
        });

        clearTimeout(timeout);

        const responseBody = await response.text();

        res.json({
          ok: response.ok,
          statusCode: response.status,
          headers: Object.fromEntries(response.headers.entries()),
          body: responseBody.slice(0, 2000),
          sentPayload: payload,
          sentSignature: signature,
        });
      } catch (error: any) {
        if (
          error.message?.includes("HTTPS") ||
          error.message?.includes("private") ||
          error.message?.includes("Invalid URL")
        ) {
          res.status(422).json({ error: error.message });
          return;
        }
        res.status(502).json({
          ok: false,
          error: error.message || "Failed to reach target URL",
          sentPayload: {
            event: (req as any).validatedBody?.event,
            timestamp: new Date().toISOString(),
            data: { message: "This is a test event from StellarGrant" },
          },
        });
      }
    },
  );

  // ---------------------------------------------------------------------------
  // Admin endpoint to list all subscriptions (admin only)
  // ---------------------------------------------------------------------------

  /**
   * @openapi
   * /webhooks/admin/all:
   *   get:
   *     tags:
   *       - Webhooks
   *     summary: List all webhook subscriptions (admin)
   *     description: Lists up to 100 webhook subscriptions across all users. Requires the `admin:all` RBAC permission.
   *     parameters:
   *       - in: header
   *         name: x-stellar-address
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-signature
   *         required: true
   *         schema: { type: string, format: byte }
   *       - in: header
   *         name: x-stellar-nonce
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-timestamp
   *         required: true
   *         schema: { type: integer }
   *     responses:
   *       200:
   *         description: All webhook subscriptions
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   type: array
   *                   items:
   *                     type: object
   *                     properties:
   *                       id: { type: integer }
   *                       targetUrl: { type: string, format: uri }
   *                       events:
   *                         type: array
   *                         items:
   *                           $ref: '#/components/schemas/WebhookEventType'
   *                       isActive: { type: boolean }
   *                       failureCount: { type: integer }
   *                       ownerAddress: { type: string, nullable: true }
   *                       communityId: { type: integer, nullable: true }
   *                       createdAt: { type: string, format: date-time }
   *                 total: { type: integer }
   *       401:
   *         description: Missing or invalid signed authentication
   *       403:
   *         description: Forbidden — requires admin:all permission
   *       500:
   *         description: Failed to list subscriptions
   */
  router.get(
    "/admin/all",
    requirePermission("admin:all" as Permission),
    async (_req, res, next) => {
      try {
        const [subscriptions, total] = await subscriptionRepo.findAndCount({
          order: { createdAt: "DESC" },
          take: 100,
        });

        const sanitized = subscriptions.map((sub) => ({
          id: sub.id,
          targetUrl: sub.targetUrl,
          events: sub.events,
          isActive: sub.isActive,
          failureCount: sub.failureCount,
          ownerAddress: sub.ownerAddress,
          communityId: sub.communityId,
          createdAt: sub.createdAt,
        }));

        res.json({ data: sanitized, total });
      } catch (error) {
        next(error);
      }
    },
  );

  return router;
};
