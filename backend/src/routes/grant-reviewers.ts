import { Router } from "express";
import { Repository } from "typeorm";
import { z } from "zod";
import { GrantReviewer } from "../entities/GrantReviewer";
import { Grant } from "../entities/Grant";
import { SignatureService } from "../services/signature-service";
import { NonceService, NonceReplayError } from "../services/nonce-service";

const addReviewerSchema = z.object({
  grantId: z.number().int().positive(),
  reviewerStellarAddress: z.string().min(10).max(120),
  address: z.string().min(10).max(120),
  nonce: z.string().min(8).max(80),
  timestamp: z.number().int().positive(),
  signature: z.string().min(32),
});

export const buildGrantReviewerRouter = (
  reviewerRepo: Repository<GrantReviewer>,
  signatureService: SignatureService,
  grantRepo: Repository<Grant>,
  nonceService: NonceService,
) => {
  const router = Router();

  /**
   * @openapi
   * /grant_reviewers:
   *   post:
   *     summary: Assign a reviewer to a grant
   *     description: Adds a reviewer after verifying the grant owner's signed intent. The nonce is single-use and the timestamp must be within five minutes.
   *     requestBody:
   *       required: true
   *       content:
   *         application/json:
   *           schema:
   *             type: object
   *             required: [grantId, reviewerStellarAddress, address, nonce, timestamp, signature]
   *             properties:
   *               grantId: { type: integer, minimum: 1 }
   *               reviewerStellarAddress: { type: string }
   *               address: { type: string, description: Stellar address of the grant owner signing the request }
   *               nonce: { type: string }
   *               timestamp: { type: integer, description: Unix timestamp in milliseconds }
   *               signature: { type: string, description: Base64 signature of the add-reviewer intent }
   *     responses:
   *       201:
   *         description: Reviewer assigned
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data: { type: object, description: Created grant reviewer record }
   *       400: { description: Invalid payload or expired intent timestamp }
   *       401: { description: Invalid Stellar signature }
   *       403: { description: Signer is not the grant owner }
   *       404: { description: Grant not found }
   *       409: { description: Nonce replay or reviewer already assigned }
   */
  // Add a reviewer to a grant — grant owner only, signature-verified (#1238).
  router.post("/", async (req, res, next) => {
    try {
      const parsed = addReviewerSchema.safeParse(req.body);
      if (!parsed.success) {
        return res.status(400).json({ error: "Invalid payload", details: parsed.error.issues });
      }
      const payload = parsed.data;

      const maxSkewMs = 5 * 60 * 1000;
      if (Math.abs(Date.now() - payload.timestamp) > maxSkewMs) {
        return res.status(400).json({ error: "Expired intent timestamp" });
      }

      let isSignatureValid = false;
      try {
        isSignatureValid = signatureService.verifyAddReviewer(payload);
      } catch {
        isSignatureValid = false;
      }
      if (!isSignatureValid) {
        return res.status(401).json({ error: "Invalid Stellar signature" });
      }

      await nonceService.consume(payload.nonce);

      const grant = await grantRepo.findOne({ where: { id: payload.grantId } });
      if (!grant) {
        return res.status(404).json({ error: "Grant not found" });
      }

      const owner = grant.owner || grant.recipient;
      if (owner !== payload.address) {
        return res.status(403).json({ error: "Only the grant owner can add reviewers" });
      }

      const reviewer = reviewerRepo.create({
        grantId: payload.grantId,
        reviewerStellarAddress: payload.reviewerStellarAddress,
      });
      await reviewerRepo.save(reviewer);
      return res.status(201).json({ data: reviewer });
    } catch (error: unknown) {
      if (error instanceof NonceReplayError) {
        return res.status(409).json({ error: "Signature nonce has already been used" });
      }
      const dbError = error as {
        code?: string;
        message?: string;
        driverError?: { code?: string; message?: string };
      };
      const errorCode = dbError?.code ?? dbError?.driverError?.code;
      const errorMessage = dbError?.driverError?.message ?? dbError?.message ?? "";
      if (
        errorCode === "23505" ||
        errorCode === "SQLITE_CONSTRAINT" ||
        /UNIQUE constraint failed|unique constraint/i.test(errorMessage)
      ) {
        return res.status(409).json({ error: "Reviewer already exists for this grant" });
      }
      next(error);
    }
  });

  // List reviewers for a grant
  /**
   * @openapi
   * /grant_reviewers/grant/{grantId}:
   *   get:
   *     summary: List reviewers for a grant
   *     parameters:
   *       - { in: path, name: grantId, required: true, schema: { type: integer } }
   *     responses:
    *       200: { description: Reviewer records, or an empty array when none are assigned }
   */
  router.get("/grant/:grantId", async (req, res) => {
    const grantId = Number(req.params.grantId);
    if (!Number.isInteger(grantId) || grantId <= 0) {
      return res.status(400).json({ error: "Invalid grantId" });
    }
    const reviewers = await reviewerRepo.find({ where: { grantId } });
    res.json({ data: reviewers });
  });

  /**
   * @openapi
   * /grant_reviewers/{id}:
   *   delete:
   *     summary: Remove a grant reviewer
   *     parameters:
   *       - in: path
   *         name: id
   *         required: true
   *         schema: { type: integer }
   *         description: Grant reviewer record ID
   *     responses:
   *       200:
   *         description: Reviewer removal result
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 success: { type: boolean, example: true }
   */
  // Remove a reviewer from a grant
  router.delete("/:id", async (req, res, next) => {
    try {
      const id = Number(req.params.id);
      if (!Number.isInteger(id) || id <= 0) {
        return res.status(400).json({ error: "Invalid reviewer id" });
      }
      await reviewerRepo.delete(id);
      return res.json({ success: true });
    } catch (error) {
      return next(error);
    }
  });

  return router;
};
