import { RequestHandler, Router } from "express";
import { Repository, DataSource } from "typeorm";
import { z } from "zod";
import { Keypair, StrKey } from "@stellar/stellar-sdk";
import { Grant } from "../entities/Grant";
import { WebhookDispatcher } from "../services/webhook-dispatcher";
import {
  validateBody,
  validateParams,
} from "../middlewares/validation-middleware";
import { stellarAddressSchema, idParamSchema } from "../schemas";

const MAX_SKEW_MS = 5 * 60 * 1000;

const draftSchema = z
  .object({
    title: z.string().min(10).max(120).optional(),
    description: z.string().optional(),
    recipientAddress: z
      .string()
      .regex(/^G[A-Z2-7]{55}$/)
      .optional(),
    totalBudget: z.number().positive().optional(),
    budgetToken: z.enum(["native", "USDC"]).optional(),
    milestones: z
      .array(z.object({ title: z.string(), reward: z.number().optional() }))
      .optional(),
    reviewers: z.array(z.string().regex(/^G[A-Z2-7]{55}$/)).optional(),
    quorum: z.number().int().min(1).optional(),
  })
  .partial();

const draftCreateSchema = z.object({
  address: stellarAddressSchema,
  signature: z.string().min(32),
  nonce: z.string().min(8).max(80),
  timestamp: z.number().int().positive(),
  draft: draftSchema,
});

const draftUpdateSchema = z.object({
  address: stellarAddressSchema,
  signature: z.string().min(32),
  nonce: z.string().min(8).max(80),
  timestamp: z.number().int().positive(),
  draft: draftSchema,
});

const draftPublishSchema = z.object({
  address: stellarAddressSchema,
  signature: z.string().min(32),
  nonce: z.string().min(8).max(80),
  timestamp: z.number().int().positive(),
});

function buildDraftIntentMessage(payload: {
  address: string;
  nonce: string;
  timestamp: number;
  action: string;
  draftId?: number;
}): string {
  const parts = [
    "stellargrant:draft:v1",
    payload.address,
    payload.nonce,
    payload.timestamp,
    payload.action,
  ];
  if (payload.draftId !== undefined) {
    parts.push(payload.draftId.toString());
  }
  return parts.join("|");
}

function verifySignature(params: {
  address: string;
  signature: string;
  message: string;
}): boolean {
  if (!StrKey.isValidEd25519PublicKey(params.address)) return false;
  const keypair = Keypair.fromPublicKey(params.address);
  return keypair.verify(
    Buffer.from(params.message, "utf8"),
    Buffer.from(params.signature, "base64"),
  );
}

function calculateCompleteness(draftData: Record<string, unknown>): number {
  const requiredFields = [
    "title",
    "description",
    "recipientAddress",
    "totalBudget",
    "budgetToken",
    "milestones",
    "reviewers",
    "quorum",
  ];
  const filledFields = requiredFields.filter((field) => {
    const value = draftData[field];
    if (value === undefined || value === null) return false;
    if (Array.isArray(value) && value.length === 0) return false;
    if (typeof value === "string" && value.trim() === "") return false;
    return true;
  });
  return filledFields.length / requiredFields.length;
}

export const buildGrantDraftsRouter = (
  dataSource: DataSource,
  webhookDispatcher: WebhookDispatcher,
  signedAuth: RequestHandler,
) => {
  const router = Router();
  const grantRepo: Repository<Grant> = dataSource.getRepository(Grant);

  /**
   * @openapi
   * /grants/draft:
   *   post:
   *     summary: Create a grant draft
   *     description: Creates a draft using a signed intent in the request body.
   *     requestBody:
   *       required: true
   *       content:
   *         application/json:
   *           schema:
   *             type: object
   *             required: [address, signature, nonce, timestamp, draft]
   *             properties:
   *               address: { type: string, description: Stellar public key of the draft owner }
   *               signature: { type: string, description: Base64 signature of the create intent }
   *               nonce: { type: string, minLength: 8, maxLength: 80 }
   *               timestamp: { type: integer, description: Unix timestamp in milliseconds; must be within five minutes }
   *               draft:
   *                 type: object
   *                 properties:
   *                   title: { type: string, minLength: 10, maxLength: 120 }
   *                   description: { type: string }
   *                   recipientAddress: { type: string }
    *                   totalBudget: { type: number, minimum: 0, exclusiveMinimum: true }
   *                   budgetToken: { type: string, enum: [native, USDC] }
   *                   milestones: { type: array, items: { type: object } }
   *                   reviewers: { type: array, items: { type: string } }
   *                   quorum: { type: integer, minimum: 1 }
   *     responses:
   *       201:
   *         description: Draft created
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   type: object
   *                   properties:
   *                     draftId: { type: integer }
   *                     savedAt: { type: string, format: date-time }
   *                     completeness: { type: number, minimum: 0, maximum: 1 }
   *       400: { description: Invalid payload or expired intent timestamp }
   *       401: { description: Invalid Stellar signature }
   */
  // POST /grants/draft - create a new draft grant
  router.post(
    "/draft",
    validateBody(draftCreateSchema),
    async (req, res, next) => {
      try {
        const { address, signature, nonce, timestamp, draft } = (req as any)
          .validatedBody;

        if (Math.abs(Date.now() - timestamp) > MAX_SKEW_MS) {
          res.status(400).json({ error: "Expired intent timestamp" });
          return;
        }

        const message = buildDraftIntentMessage({
          address,
          nonce,
          timestamp,
          action: "create",
        });
        const ok = verifySignature({ address, signature, message });
        if (!ok) {
          res.status(401).json({ error: "Invalid signature" });
          return;
        }

        const grant = grantRepo.create({
          title: draft.title || "",
          description: draft.description || null,
          recipient: draft.recipientAddress || address,
          totalAmount: draft.totalBudget ? draft.totalBudget.toString() : "0",
          status: "draft",
          isDraft: true,
          draftData: draft,
          owner: address,
        });

        const saved = await grantRepo.save(grant);
        const completeness = calculateCompleteness(saved.draftData || {});

        res.status(201).json({
          data: {
            draftId: saved.id,
            savedAt: saved.updatedAt,
            completeness,
          },
        });
      } catch (error) {
        next(error);
      }
    },
  );

  // GET /grants/draft/:id - get a draft by ID (owner only)
  /**
   * @openapi
   * /grants/draft/{id}:
   *   get:
   *     summary: Get a grant draft
   *     description: Reads a draft using the signer's intent query parameters; the signer must be its owner or recipient.
   *     parameters:
   *       - { in: path, name: id, required: true, schema: { type: integer } }
   *       - { in: query, name: address, required: true, schema: { type: string } }
   *       - { in: query, name: signature, required: true, schema: { type: string }, description: Base64 read-intent signature }
   *       - { in: query, name: nonce, required: true, schema: { type: string } }
   *       - { in: query, name: timestamp, required: true, schema: { type: integer }, description: Unix milliseconds; valid for five minutes }
   *     responses:
   *       200: { description: Draft data, completeness, and saved timestamp }
   *       400: { description: Invalid draft or expired intent }
   *       401: { description: Missing or invalid signed intent }
   *       403: { description: Signer does not own or receive the draft }
   *       404: { description: Draft not found }
   */
  router.get(
    "/draft/:id",
    validateParams(idParamSchema),
    async (req, res, next) => {
      try {
        const { id } = (req as any).validatedParams;

        const grant = await grantRepo.findOne({ where: { id, isDraft: true } });
        if (!grant) {
          res.status(404).json({ error: "Draft not found" });
          return;
        }

        if (!grant.isDraft) {
          res.status(400).json({ error: "Not a draft" });
          return;
        }

        // Require proper signature verification using the same pattern as POST/PATCH/publish
        const address = req.query.address as string;
        const signature = req.query.signature as string;
        const nonce = req.query.nonce as string;
        const timestamp = req.query.timestamp
          ? parseInt(req.query.timestamp as string, 10)
          : undefined;

        if (!address || !signature || !nonce || !timestamp) {
          res.status(401).json({
            error:
              "Missing required auth parameters: address, signature, nonce, timestamp",
          });
          return;
        }

        if (Math.abs(Date.now() - timestamp) > MAX_SKEW_MS) {
          res.status(400).json({ error: "Expired intent timestamp" });
          return;
        }

        const message = buildDraftIntentMessage({
          address,
          nonce,
          timestamp,
          action: "read",
          draftId: id,
        });
        const ok = verifySignature({ address, signature, message });
        if (!ok) {
          res.status(401).json({ error: "Invalid signature" });
          return;
        }

        if (address !== grant.owner && address !== grant.recipient) {
          res.status(403).json({ error: "Access denied" });
          return;
        }

        const completeness = calculateCompleteness(grant.draftData || {});

        res.json({
          data: {
            id: grant.id,
            draftData: grant.draftData,
            completeness,
            savedAt: grant.updatedAt,
          },
        });
      } catch (error) {
        next(error);
      }
    },
  );

  // PATCH /grants/draft/:id - update draft fields
  /**
   * @openapi
   * /grants/draft/{id}:
   *   patch:
   *     summary: Update a grant draft
   *     description: Merges the supplied draft fields into the saved draft; the signed update intent is in the request body.
   *     parameters:
   *       - { in: path, name: id, required: true, schema: { type: integer } }
   *     requestBody:
   *       required: true
   *       content:
   *         application/json:
   *           schema:
   *             type: object
   *             required: [address, signature, nonce, timestamp, draft]
   *             properties:
   *               address: { type: string }
   *               signature: { type: string, description: Base64 update-intent signature }
   *               nonce: { type: string }
   *               timestamp: { type: integer, description: Unix milliseconds; valid for five minutes }
   *               draft: { type: object, additionalProperties: true }
   *     responses:
   *       200: { description: Updated draft ID, saved timestamp, and completeness }
   *       400: { description: Invalid payload, expired intent, or resource is not a draft }
   *       401: { description: Invalid signature }
   *       403: { description: Signer does not own or receive the draft }
   *       404: { description: Draft not found }
   */
  router.patch(
    "/draft/:id",
    validateParams(idParamSchema),
    validateBody(draftUpdateSchema),
    async (req, res, next) => {
      try {
        const { id } = (req as any).validatedParams;
        const { address, signature, nonce, timestamp, draft } = (req as any)
          .validatedBody;

        if (Math.abs(Date.now() - timestamp) > MAX_SKEW_MS) {
          res.status(400).json({ error: "Expired intent timestamp" });
          return;
        }

        const message = buildDraftIntentMessage({
          address,
          nonce,
          timestamp,
          action: "update",
          draftId: id,
        });
        const ok = verifySignature({ address, signature, message });
        if (!ok) {
          res.status(401).json({ error: "Invalid signature" });
          return;
        }

        const grant = await grantRepo.findOne({ where: { id, isDraft: true } });
        if (!grant) {
          res.status(404).json({ error: "Draft not found" });
          return;
        }

        if (!grant.isDraft) {
          res.status(400).json({ error: "Not a draft" });
          return;
        }

        if (address !== grant.owner && address !== grant.recipient) {
          res.status(403).json({ error: "Access denied" });
          return;
        }

        // Deep merge draftData
        const currentDraftData = (grant.draftData || {}) as Record<
          string,
          unknown
        >;
        const mergedDraftData = { ...currentDraftData, ...draft };

        grant.draftData = mergedDraftData;
        const saved = await grantRepo.save(grant);
        const completeness = calculateCompleteness(saved.draftData || {});

        res.json({
          data: {
            draftId: saved.id,
            savedAt: saved.updatedAt,
            completeness,
          },
        });
      } catch (error) {
        next(error);
      }
    },
  );

  // POST /grants/draft/:id/publish - publish the draft
  router.post(
    "/draft/:id/publish",
    validateParams(idParamSchema),
    validateBody(draftPublishSchema),
    async (req, res, next) => {
      try {
        const { id } = (req as any).validatedParams;
        const { address, signature, nonce, timestamp } = (req as any)
          .validatedBody;

        if (Math.abs(Date.now() - timestamp) > MAX_SKEW_MS) {
          res.status(400).json({ error: "Expired intent timestamp" });
          return;
        }

        const message = buildDraftIntentMessage({
          address,
          nonce,
          timestamp,
          action: "publish",
          draftId: id,
        });
        const ok = verifySignature({ address, signature, message });
        if (!ok) {
          res.status(401).json({ error: "Invalid signature" });
          return;
        }

        const grant = await grantRepo.findOne({ where: { id, isDraft: true } });
        if (!grant) {
          res.status(404).json({ error: "Draft not found" });
          return;
        }

        if (!grant.isDraft) {
          res.status(400).json({ error: "Not a draft" });
          return;
        }

        if (address !== grant.owner && address !== grant.recipient) {
          res.status(403).json({ error: "Access denied" });
          return;
        }

        const completeness = calculateCompleteness(grant.draftData || {});
        if (completeness < 1.0) {
          res.status(400).json({
            error: "Draft is incomplete. All required fields must be filled.",
          });
          return;
        }

        // Return unsigned XDR for the frontend to sign
        // In a real implementation, this would call the Soroban client to build the transaction
        // For now, we'll return a placeholder
        const unsignedXdr =
          "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"; // Placeholder

        res.json({
          data: {
            unsignedXdr,
            draftId: grant.id,
          },
        });
      } catch (error) {
        next(error);
      }
    },
  );

  // DELETE /grants/draft/:id - delete a draft
  /**
   * @openapi
   * /grants/draft/{id}:
   *   delete:
   *     summary: Delete a grant draft
   *     description: Removes the draft record after verifying the owner's signed delete intent; this route currently removes the database row rather than retaining a soft-deleted record.
   *     parameters:
   *       - { in: path, name: id, required: true, schema: { type: integer } }
   *       - { in: query, name: address, required: true, schema: { type: string } }
   *       - { in: query, name: signature, required: true, schema: { type: string }, description: Base64 delete-intent signature }
   *       - { in: query, name: nonce, required: true, schema: { type: string } }
   *       - { in: query, name: timestamp, required: true, schema: { type: integer }, description: Unix milliseconds; valid for five minutes }
   *     responses:
   *       204: { description: Draft deleted }
   *       400: { description: Expired intent or resource is not a draft }
   *       401: { description: Missing or invalid signed intent }
   *       403: { description: Signer does not own or receive the draft }
   *       404: { description: Draft not found }
   */
  router.delete(
    "/draft/:id",
    validateParams(idParamSchema),
    async (req, res, next) => {
      try {
        const { id } = (req as any).validatedParams;

        // Require proper signature verification using the same pattern as POST/PATCH/publish
        const address = req.query.address as string;
        const signature = req.query.signature as string;
        const nonce = req.query.nonce as string;
        const timestamp = req.query.timestamp
          ? parseInt(req.query.timestamp as string, 10)
          : undefined;

        if (!address || !signature || !nonce || !timestamp) {
          res
            .status(401)
            .json({
              error:
                "Missing required auth parameters: address, signature, nonce, timestamp",
            });
          return;
        }

        if (Math.abs(Date.now() - timestamp) > MAX_SKEW_MS) {
          res.status(400).json({ error: "Expired intent timestamp" });
          return;
        }

        const message = buildDraftIntentMessage({
          address,
          nonce,
          timestamp,
          action: "delete",
          draftId: id,
        });
        const ok = verifySignature({ address, signature, message });
        if (!ok) {
          res.status(401).json({ error: "Invalid signature" });
          return;
        }

        const grant = await grantRepo.findOne({ where: { id } });
        if (!grant) {
          res.status(404).json({ error: "Draft not found" });
          return;
        }

        if (!grant.isDraft) {
          res.status(400).json({ error: "Not a draft" });
          return;
        }

        if (address !== grant.owner && address !== grant.recipient) {
          res.status(403).json({ error: "Access denied" });
          return;
        }

        await grantRepo.softRemove(grant);

        res.status(204).send();
      } catch (error) {
        next(error);
      }
    },
  );

  // GET /users/:address/drafts - list all drafts for this address
  /**
   * @openapi
   * /grants/users/{address}/drafts:
   *   get:
   *     summary: List drafts for a Stellar address
   *     description: Requires signed-user authentication headers, and the authenticated Stellar address must match the path parameter.
   *     parameters:
   *       - { in: path, name: address, required: true, schema: { type: string, pattern: '^G[A-Z2-7]{55}$' } }
   *       - { in: header, name: x-stellar-address, required: true, schema: { type: string } }
    *       - { in: header, name: x-stellar-signature, required: true, schema: { type: string }, description: Base64 signature for the signed GET path }
   *       - { in: header, name: x-stellar-nonce, required: true, schema: { type: string } }
   *       - { in: header, name: x-stellar-timestamp, required: true, schema: { type: integer }, description: Unix milliseconds; valid for five minutes }
   *     responses:
   *       200: { description: Draft list with id, title, completeness, and savedAt fields }
   *       400: { description: Invalid Stellar address }
   *       401: { description: Missing, expired, or invalid authentication headers }
   *       403: { description: Authenticated address does not match the requested address }
   */
  router.get("/users/:address/drafts", signedAuth, async (req: any, res, next) => {
    try {
      const { address } = req.params;

      // Callers may only list drafts for an address they proved they control (#1206).
      if (req.user?.stellarAddress !== address) {
        res.status(403).json({ error: "Access denied" });
        return;
      }

      if (!StrKey.isValidEd25519PublicKey(address)) {
        res.status(400).json({ error: "Invalid Stellar address" });
        return;
      }

      const drafts = await grantRepo.find({
        where: { isDraft: true, owner: address },
        order: { updatedAt: "DESC" },
      });

      const draftsWithCompleteness = drafts.map((draft) => ({
        id: draft.id,
        title: draft.draftData?.title || draft.title,
        completeness: calculateCompleteness(draft.draftData || {}),
        savedAt: draft.updatedAt,
      }));

      res.json({ data: draftsWithCompleteness });
    } catch (error) {
      next(error);
    }
  });

  return router;
};
