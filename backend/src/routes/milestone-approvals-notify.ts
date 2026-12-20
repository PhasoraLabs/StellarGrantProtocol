import { Router } from "express";
import { Repository } from "typeorm";
import { z } from "zod";
import { MilestoneApproval } from "../entities/MilestoneApproval";
import { Grant } from "../entities/Grant";
import { GrantReviewer } from "../entities/GrantReviewer";
import { User } from "../entities/User";
import { getEmailTemplate, sendEmail } from "../services/email-service";
import { WebhookDispatcher } from "../services/webhook-dispatcher";
import { WebhookEventType } from "../entities/WebhookSubscription";
import { SignatureService } from "../services/signature-service";
import { NonceService, NonceReplayError } from "../services/nonce-service";
import { walletLimiters } from "../middlewares/rate-limiter";
import { StrKey } from "@stellar/stellar-sdk";
import { AuthenticatedRequest } from "../types/auth";

const approvalSchema = z.object({
  grantId: z.number().int().positive(),
  milestoneIdx: z.number().int().nonnegative(),
  reviewerStellarAddress: z.string().regex(/^G[A-Z2-7]{55}$/),
  approved: z.boolean(),
  address: z.string().regex(/^G[A-Z2-7]{55}$/),
  nonce: z.string().min(8).max(80),
  timestamp: z.number().int().positive(),
  signature: z.string().min(32),
});

export const buildMilestoneApprovalNotifyRouter = (
  approvalRepo: Repository<MilestoneApproval>,
  grantRepo: Repository<Grant>,
  userRepo: Repository<User>,
  reviewerRepoOrDispatcher?: Repository<GrantReviewer> | WebhookDispatcher,
  signatureService?: SignatureService,
  nonceService?: NonceService,
  webhookDispatcher?: WebhookDispatcher,
) => {
  // Support both old 4-arg call (approvalRepo, grantRepo, userRepo, dispatcher)
  // and new 7-arg call (approvalRepo, grantRepo, userRepo, reviewerRepo,
  // signatureService, nonceService, dispatcher).
  let resolvedDispatcher: WebhookDispatcher | undefined;
  if (
    reviewerRepoOrDispatcher instanceof WebhookDispatcher ||
    (reviewerRepoOrDispatcher != null &&
      "dispatch" in reviewerRepoOrDispatcher &&
      typeof (reviewerRepoOrDispatcher as any).dispatch === "function")
  ) {
    resolvedDispatcher = reviewerRepoOrDispatcher as WebhookDispatcher;
  } else {
    resolvedDispatcher = webhookDispatcher;
  }

  const router = Router();

  // Reviewer approves a milestone and triggers notification to grant owner
  // Requires rate limiting (#1251) to prevent notification spam
  router.post("/notify", walletLimiters.milestoneApproval, async (req, res) => {
    const body = req.body as {
      grantId?: unknown;
      milestoneIdx?: unknown;
      reviewerStellarAddress?: unknown;
      approved?: unknown;
    } | undefined;
    const { grantId, milestoneIdx, reviewerStellarAddress, approved } = body ?? {};
    if (
      !Number.isInteger(grantId) || Number(grantId) < 1 ||
      !Number.isInteger(milestoneIdx) || Number(milestoneIdx) < 0 ||
      typeof reviewerStellarAddress !== "string" ||
      !StrKey.isValidEd25519PublicKey(reviewerStellarAddress) ||
      typeof approved !== "boolean"
    ) {
      return res.status(400).json({ error: "grantId, milestoneIdx, reviewerStellarAddress, and approved are required" });
    }

    const authenticatedAddress = (req as AuthenticatedRequest).user?.stellarAddress;
    if (!authenticatedAddress || authenticatedAddress !== reviewerStellarAddress) {
      return res.status(401).json({ error: "A valid signature from the reviewer is required" });
    }

    const validatedGrantId = grantId as number;
    const validatedMilestoneIdx = milestoneIdx as number;
    const validatedReviewerAddress = reviewerStellarAddress as string;
    const validatedApproved = approved as boolean;

    // Check for duplicate approval (dedup) (#1251)
    const existing = await approvalRepo.findOne({
      where: { grantId: validatedGrantId, milestoneIdx: validatedMilestoneIdx, reviewerStellarAddress: validatedReviewerAddress },
    });
    if (existing) {
      return res.status(409).json({ error: "Duplicate approval: this reviewer has already voted on this milestone" });
    }

    const approval = approvalRepo.create({
      grantId: validatedGrantId,
      milestoneIdx: validatedMilestoneIdx,
      reviewerStellarAddress: validatedReviewerAddress,
      approved: validatedApproved,
    });
    await approvalRepo.save(approval);

    // Notify grant owner if approved
    if (validatedApproved) {
      const grant = await grantRepo.findOne({ where: { id: validatedGrantId } });
      if (grant) {
        const owner = await userRepo.findOne({ where: { stellarAddress: grant.recipient } });
        if (owner && owner.email && owner.notifyMilestoneApproved) {
          const emailData = {
            grantTitle: grant.title,
            milestoneTitle: `#${validatedMilestoneIdx}`,
          };
          const { subject, html } = getEmailTemplate('milestone_approved', emailData);
          await sendEmail({ to: owner.email, subject, html });
        }
      }

      await resolvedDispatcher?.dispatch(WebhookEventType.MILESTONE_APPROVED, {
        grantId: validatedGrantId,
        milestoneIdx: validatedMilestoneIdx,
        reviewerStellarAddress: validatedReviewerAddress,
        approved: validatedApproved,
      });
    } else {
      await resolvedDispatcher?.dispatch(WebhookEventType.MILESTONE_REJECTED, {
        grantId: validatedGrantId,
        milestoneIdx: validatedMilestoneIdx,
        reviewerStellarAddress: validatedReviewerAddress,
        approved: validatedApproved,
      });
    }

    return res.json({ ok: true, data: approval });
  });

  return router;
};
