import { Router } from "express";
import { Repository } from "typeorm";
import { Keypair, StrKey } from "@stellar/stellar-sdk";
import { createHash } from "node:crypto";
import { Contributor } from "../entities/Contributor";
import { Grant } from "../entities/Grant";
import { validateBody, validateParams } from "../middlewares/validation-middleware";
import { profileUpdateSchema, addressParamSchema } from "../schemas";

const MAX_SKEW_MS = 5 * 60 * 1000;

function buildProfileIntentMessage(payload: {
  address: string;
  nonce: string;
  timestamp: number;
  patch: Record<string, unknown>;
}): string {
  // canonical payload for signing: stable field order via JSON.stringify on a reduced object
  const patchJson = JSON.stringify(payload.patch);
  return [
    "stellargrant:profile_update:v1",
    payload.address,
    payload.nonce,
    payload.timestamp,
    "PATCH:/profiles/me",
    patchJson,
  ].join("|");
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

function toProfile(c: Contributor, grants?: Grant[]) {
  return {
    address: c.address,
    bio: c.bio ?? null,
    profilePictureUrl: c.profilePictureUrl ?? null,
    githubUrl: c.githubUrl ?? null,
    twitterUrl: c.twitterUrl ?? null,
    linkedinUrl: c.linkedinUrl ?? null,
    updatedAt: c.updatedAt,
    grants: grants?.map(g => ({
      id: g.id,
      title: g.title,
      status: g.status,
      totalAmount: g.totalAmount,
      tags: g.tags,
    })) ?? [],
  };
}

function computeETag(profile: ReturnType<typeof toProfile>): string {
  const profileJson = JSON.stringify(profile);
  return createHash("sha256").update(profileJson).digest("base64");
}

export const buildProfilesRouter = (contributorRepo: Repository<Contributor>, grantRepo: Repository<Grant>) => {
  const router = Router();

  /**
   * @openapi
   * components:
   *   schemas:
   *     ProfileGrantSummary:
   *       type: object
   *       properties:
   *         id: { type: integer }
   *         title: { type: string }
   *         status: { type: string }
   *         totalAmount: { type: string }
   *         tags:
   *           type: array
   *           items: { type: string }
   *     ContributorProfile:
   *       type: object
   *       properties:
   *         address: { type: string }
   *         bio: { type: string, nullable: true }
   *         profilePictureUrl: { type: string, format: uri, nullable: true }
   *         githubUrl: { type: string, format: uri, nullable: true }
   *         twitterUrl: { type: string, format: uri, nullable: true }
   *         linkedinUrl: { type: string, format: uri, nullable: true }
   *         updatedAt: { type: string, format: date-time }
   *         grants:
   *           type: array
   *           items:
   *             $ref: '#/components/schemas/ProfileGrantSummary'
   *     ProfileUpdateRequest:
   *       type: object
   *       required: [address, signature, nonce, timestamp]
   *       properties:
   *         address: { type: string, minLength: 10, maxLength: 120 }
   *         signature: { type: string, minLength: 32, format: byte }
   *         nonce: { type: string, minLength: 8, maxLength: 80 }
   *         timestamp:
   *           type: integer
   *           description: Unix timestamp in milliseconds (must be within 5 minutes of server time).
   *         bio: { type: string, maxLength: 500, nullable: true }
   *         profilePictureUrl: { type: string, format: uri, maxLength: 2048, nullable: true }
   *         githubUrl:
   *           type: string
   *           format: uri
   *           maxLength: 2048
   *           nullable: true
   *           description: Must match https://github.com/<username>.
   *         twitterUrl: { type: string, format: uri, maxLength: 2048, nullable: true }
   *         linkedinUrl: { type: string, format: uri, maxLength: 2048, nullable: true }
   * /profiles/{address}:
   *   get:
   *     tags:
   *       - Profiles
   *     summary: Get contributor profile
   *     description: >
   *       Returns the public profile and associated grants for a Stellar
   *       contributor address. Computes a SHA-256 ETag over the profile payload
   *       and supports conditional requests via the If-None-Match header.
   *     parameters:
   *       - in: path
   *         name: address
   *         required: true
   *         schema: { type: string, minLength: 10, maxLength: 120 }
   *       - in: header
   *         name: If-None-Match
   *         required: false
   *         schema: { type: string }
   *         description: ETag from a prior response; returns 304 Not Modified when unchanged.
   *     responses:
   *       200:
   *         description: Contributor profile
   *         headers:
   *           ETag:
   *             description: Base64-encoded SHA-256 digest of the serialized profile payload.
   *             schema: { type: string }
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   $ref: '#/components/schemas/ContributorProfile'
   *       304:
   *         description: Profile has not changed (ETag matched If-None-Match)
   *       400:
   *         description: Invalid Stellar address parameter
   *       404:
   *         description: Profile not found
   *       500:
   *         description: Failed to retrieve profile
   */
  router.get("/:address", validateParams(addressParamSchema), async (req, res, next) => {
    try {
      const { address } = (req as any).validatedParams;

      const contributor = await contributorRepo.findOne({ where: { address } });
      if (!contributor) {
        res.status(404).json({ error: "Profile not found" });
        return;
      }

      const grants = await grantRepo.find({ where: { recipient: address } });
      const profile = toProfile(contributor, grants);
      const etag = computeETag(profile);

      const ifNoneMatch = req.header("If-None-Match");
      if (ifNoneMatch === etag) {
        res.status(304).end();
        return;
      }

      res.set("ETag", etag);
      res.json({ data: profile });
    } catch (error) {
      next(error);
    }
  });

  /**
   * @openapi
   * /profiles/me:
   *   patch:
   *     tags:
   *       - Profiles
   *     summary: Update authenticated contributor profile
   *     description: >
   *       Updates (or creates) the contributor profile for the signing Stellar
   *       address. Requires a signed profile update intent payload verifiable
   *       against the contributor's Ed25519 public key.
   *     requestBody:
   *       required: true
   *       content:
   *         application/json:
   *           schema:
   *             $ref: '#/components/schemas/ProfileUpdateRequest'
   *     responses:
   *       200:
   *         description: Updated contributor profile
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   $ref: '#/components/schemas/ContributorProfile'
   *       400:
   *         description: Invalid request body, invalid Stellar address, or expired intent timestamp
   *       401:
   *         description: Invalid Ed25519 signature
   *       500:
   *         description: Failed to update profile
   */
  router.patch("/me", validateBody(profileUpdateSchema), async (req, res, next) => {
    try {
      const { address, signature, nonce, timestamp, ...fields } = (req as any).validatedBody;
      if (!StrKey.isValidEd25519PublicKey(address)) {
        res.status(400).json({ error: "Invalid Stellar address" });
        return;
      }

      if (Math.abs(Date.now() - timestamp) > MAX_SKEW_MS) {
        res.status(400).json({ error: "Expired intent timestamp" });
        return;
      }

      const patch: Record<string, unknown> = {};
      for (const [k, v] of Object.entries(fields)) {
        if (v !== undefined) patch[k] = v;
      }

      const message = buildProfileIntentMessage({ address, nonce, timestamp, patch });
      const ok = verifySignature({ address, signature, message });
      if (!ok) {
        res.status(401).json({ error: "Invalid signature" });
        return;
      }

      let contributor = await contributorRepo.findOne({ where: { address } });
      if (!contributor) {
        contributor = contributorRepo.create({
          address,
          reputation: 0,
          totalGrantsCompleted: 0,
          isBlacklisted: false,
          email: null,
          emailNotifications: true,
          bio: null,
          profilePictureUrl: null,
          githubUrl: null,
          twitterUrl: null,
          linkedinUrl: null,
        });
      }

      if ("bio" in patch) contributor.bio = (patch.bio as string | null) ?? null;
      if ("profilePictureUrl" in patch) contributor.profilePictureUrl = (patch.profilePictureUrl as string | null) ?? null;
      if ("githubUrl" in patch) contributor.githubUrl = (patch.githubUrl as string | null) ?? null;
      if ("twitterUrl" in patch) contributor.twitterUrl = (patch.twitterUrl as string | null) ?? null;
      if ("linkedinUrl" in patch) contributor.linkedinUrl = (patch.linkedinUrl as string | null) ?? null;

      const saved = await contributorRepo.save(contributor);
      res.json({ data: toProfile(saved) });
    } catch (error) {
      next(error);
    }
  });

  return router;
};

