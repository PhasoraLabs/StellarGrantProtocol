import { Keypair, StrKey } from "@stellar/stellar-sdk";

export type MilestoneProofIntent = {
  grantId: number;
  milestoneIdx: number;
  proofCid: string;
  submittedBy: string;
  nonce: string;
  timestamp: number;
  signature: string;
};

export type AdminIntent = {
  address: string;
  nonce: string;
  timestamp: number;
  action: string;
  signature: string;
};

export type FeedbackIntent = {
  grantId: number;
  rating: number;
  role: "funder" | "reviewer" | "recipient";
  address: string;
  nonce: string;
  timestamp: number;
  signature: string;
};

/** Signed intent for grant-owner actions such as adding a reviewer (#1238). */
export type AddReviewerIntent = {
  grantId: number;
  reviewerStellarAddress: string;
  address: string;
  nonce: string;
  timestamp: number;
  signature: string;
};

export type MilestoneApprovalIntent = {
  grantId: number;
  milestoneIdx: number;
  reviewerStellarAddress: string;
  approved: boolean;
  address: string;
  nonce: string;
  timestamp: number;
  signature: string;
};

export type UserIntent = {
  address: string;
  nonce: string;
  timestamp: number;
  action: string;
  signature: string;
};

export type DisputeResolveIntent = {
  disputeId: number;
  approvePayout: boolean;
  resolverAddress: string;
  nonce: string;
  timestamp: number;
  signature: string;
};

export class SignatureService {
  private verifySignedMessage(address: string, message: string, signature: unknown): boolean {
    if (!StrKey.isValidEd25519PublicKey(address) || typeof signature !== "string") {
      return false;
    }

    const signatureBytes = Buffer.from(signature, "base64");
    if (signatureBytes.length !== 64 || signatureBytes.toString("base64") !== signature) {
      return false;
    }

    try {
      return Keypair.fromPublicKey(address).verify(
        Buffer.from(message, "utf8"),
        signatureBytes,
      );
    } catch {
      return false;
    }
  }

  buildUserIntentMessage(payload: Omit<UserIntent, "signature">): string {
    return [
      "stellargrant:user:v1",
      payload.address,
      payload.nonce,
      payload.timestamp,
      payload.action,
    ].join("|");
  }

  verifyUser(payload: UserIntent): boolean {
    if (
      !payload ||
      typeof payload.address !== "string" ||
      typeof payload.nonce !== "string" ||
      !payload.nonce ||
      !Number.isFinite(payload.timestamp) ||
      typeof payload.action !== "string" ||
      !payload.action
    ) {
      return false;
    }
    return this.verifySignedMessage(payload.address, this.buildUserIntentMessage(payload), payload.signature);
  }

  buildIntentMessage(payload: Omit<MilestoneProofIntent, "signature">): string {
    return [
      "stellargrant:milestone_proof:v1",
      payload.grantId,
      payload.milestoneIdx,
      payload.proofCid,
      payload.submittedBy,
      payload.nonce,
      payload.timestamp,
    ].join("|");
  }

  buildAdminIntentMessage(payload: Omit<AdminIntent, "signature">): string {
    return [
      "stellargrant:admin:v1",
      payload.address,
      payload.nonce,
      payload.timestamp,
      payload.action,
    ].join("|");
  }

  buildFeedbackIntentMessage(
    payload: Omit<FeedbackIntent, "signature">,
  ): string {
    return [
      "stellargrant:feedback:v1",
      payload.grantId,
      payload.rating,
      payload.role,
      payload.address,
      payload.nonce,
      payload.timestamp,
    ].join("|");
  }

  buildAddReviewerIntentMessage(
    payload: Omit<AddReviewerIntent, "signature">,
  ): string {
    return [
      "stellargrant:add_reviewer:v1",
      payload.grantId,
      payload.reviewerStellarAddress,
      payload.address,
      payload.nonce,
      payload.timestamp,
    ].join("|");
  }

  buildMilestoneApprovalIntentMessage(
    payload: Omit<MilestoneApprovalIntent, "signature">,
  ): string {
    return [
      "stellargrant:milestone_approval:v1",
      payload.grantId,
      payload.milestoneIdx,
      payload.reviewerStellarAddress,
      payload.approved,
      payload.address,
      payload.nonce,
      payload.timestamp,
    ].join("|");
  }

  verifyMilestoneApproval(payload: MilestoneApprovalIntent): boolean {
    try {
      if (
        payload.address !== payload.reviewerStellarAddress ||
        !StrKey.isValidEd25519PublicKey(payload.address)
      ) {
        return false;
      }
      const keypair = Keypair.fromPublicKey(payload.address);
      const message = this.buildMilestoneApprovalIntentMessage(payload);
      return keypair.verify(
        Buffer.from(message, "utf8"),
        Buffer.from(payload.signature, "base64"),
      );
    } catch {
      return false;
    }
  }

  verifyAddReviewer(payload: AddReviewerIntent): boolean {
    if (
      !payload ||
      typeof payload.address !== "string" ||
      typeof payload.reviewerStellarAddress !== "string" ||
      !StrKey.isValidEd25519PublicKey(payload.reviewerStellarAddress) ||
      !Number.isInteger(payload.grantId) ||
      payload.grantId < 1 ||
      typeof payload.nonce !== "string" ||
      !payload.nonce ||
      !Number.isFinite(payload.timestamp)
    ) {
      return false;
    }
    return this.verifySignedMessage(payload.address, this.buildAddReviewerIntentMessage(payload), payload.signature);
  }

  verify(payload: MilestoneProofIntent | FeedbackIntent): boolean {
    if (!payload || typeof payload !== "object") {
      return false;
    }
    if ("address" in payload) {
      if (
        typeof payload.address !== "string" ||
        !Number.isInteger(payload.grantId) ||
        payload.grantId < 1 ||
        !Number.isInteger(payload.rating) ||
        payload.rating < 1 || payload.rating > 5 ||
        !["funder", "reviewer", "recipient"].includes(payload.role) ||
        typeof payload.nonce !== "string" || !payload.nonce ||
        !Number.isFinite(payload.timestamp)
      ) {
        return false;
      }
      return this.verifySignedMessage(payload.address, this.buildFeedbackIntentMessage(payload), payload.signature);
    } else {
      if (
        typeof payload.submittedBy !== "string" ||
        !Number.isInteger(payload.grantId) || payload.grantId < 1 ||
        !Number.isInteger(payload.milestoneIdx) || payload.milestoneIdx < 0 ||
        typeof payload.proofCid !== "string" || !payload.proofCid ||
        typeof payload.nonce !== "string" || !payload.nonce ||
        !Number.isFinite(payload.timestamp)
      ) {
        return false;
      }
      return this.verifySignedMessage(payload.submittedBy, this.buildIntentMessage(payload), payload.signature);
    }
  }

  verifyAdmin(payload: AdminIntent): boolean {
    if (
      !payload ||
      typeof payload.address !== "string" ||
      typeof payload.nonce !== "string" || !payload.nonce ||
      !Number.isFinite(payload.timestamp) ||
      typeof payload.action !== "string" || !payload.action
    ) {
      return false;
    }
    return this.verifySignedMessage(payload.address, this.buildAdminIntentMessage(payload), payload.signature);
  }

  buildDisputeResolveIntentMessage(
    payload: Omit<DisputeResolveIntent, "signature">,
  ): string {
    return [
      "stellargrant:dispute_resolve:v1",
      payload.disputeId,
      payload.approvePayout.toString(),
      payload.resolverAddress,
      payload.nonce,
      payload.timestamp,
    ].join("|");
  }

  verifyDisputeResolve(payload: DisputeResolveIntent): boolean {
    if (!StrKey.isValidEd25519PublicKey(payload.resolverAddress)) {
      return false;
    }
    const keypair = Keypair.fromPublicKey(payload.resolverAddress);
    const message = this.buildDisputeResolveIntentMessage(payload);
    return keypair.verify(
      Buffer.from(message, "utf8"),
      Buffer.from(payload.signature, "base64"),
    );
  }
}
