import express from "express";
import request from "supertest";
import { Keypair } from "@stellar/stellar-sdk";
import { describe, expect, it } from "vitest";
import { buildSignedUserAuth } from "../../src/middlewares/signed-user-auth";
import { NonceService } from "../../src/services/nonce-service";
import { SignatureService } from "../../src/services/signature-service";
import { signedUserHeaders } from "../helpers/sign-user";

describe("SignatureService", () => {
  const service = new SignatureService();

  it("verifies a valid Ed25519 user intent and rejects tampered messages", () => {
    const signer = Keypair.random();
    const payload = {
      address: signer.publicKey(),
      nonce: "nonce-1",
      timestamp: Date.now(),
      action: "POST:/grants/1",
    };
    const signature = signer.sign(Buffer.from(service.buildUserIntentMessage(payload))).toString("base64");

    expect(service.verifyUser({ ...payload, signature })).toBe(true);
    expect(service.verifyUser({ ...payload, action: "POST:/grants/2", signature })).toBe(false);
  });

  it("verifies signatures for admin, milestone, feedback, and reviewer intents", () => {
    const signer = Keypair.random();
    const sign = (message: string) => signer.sign(Buffer.from(message)).toString("base64");
    const admin = {
      address: signer.publicKey(), nonce: "admin-1", timestamp: Date.now(),
      action: "POST:/admin/reconcile",
    };
    const milestone = {
      grantId: 1, milestoneIdx: 0, proofCid: "bafy-proof", submittedBy: signer.publicKey(),
      nonce: "proof-1", timestamp: Date.now(),
    };
    const feedback = {
      grantId: 1, rating: 5, role: "funder" as const, address: signer.publicKey(),
      nonce: "feedback-1", timestamp: Date.now(),
    };
    const addReviewer = {
      grantId: 1, reviewerStellarAddress: Keypair.random().publicKey(), address: signer.publicKey(),
      nonce: "reviewer-1", timestamp: Date.now(),
    };

    expect(service.verifyAdmin({ ...admin, signature: sign(service.buildAdminIntentMessage(admin)) })).toBe(true);
    expect(service.verify({ ...milestone, signature: sign(service.buildIntentMessage(milestone)) })).toBe(true);
    expect(service.verify({ ...feedback, signature: sign(service.buildFeedbackIntentMessage(feedback)) })).toBe(true);
    expect(service.verifyAddReviewer({ ...addReviewer, signature: sign(service.buildAddReviewerIntentMessage(addReviewer)) })).toBe(true);
  });

  it("rejects invalid public keys and malformed signatures without throwing", () => {
    expect(service.verifyUser({
      address: "not-a-stellar-key",
      nonce: "nonce",
      timestamp: Date.now(),
      action: "GET:/",
      signature: "%%%",
    })).toBe(false);

    const signer = Keypair.random();
    expect(service.verifyUser({
      address: signer.publicKey(),
      nonce: "nonce",
      timestamp: Date.now(),
      action: "GET:/",
      signature: "%%%",
    })).toBe(false);

    expect(service.verifyUser({
      address: signer.publicKey(),
      nonce: "nonce",
      timestamp: Date.now(),
      action: "GET:/",
      signature: undefined,
    } as unknown as Parameters<typeof service.verifyUser>[0])).toBe(false);
  });

  it("rejects signed requests with expired timestamps", async () => {
    const signer = Keypair.random();
    const app = express();
    app.use(buildSignedUserAuth(service, { consume: async () => undefined } as unknown as NonceService));
    app.get("/protected", (_req, res) => res.json({ ok: true }));
    app.use((err: Error, _req: express.Request, res: express.Response, _next: express.NextFunction) => {
      res.status(401).json({ error: err.message });
    });

    const headers = signedUserHeaders(signer, "GET", "/protected", {
      timestamp: Date.now() - 6 * 60 * 1000,
    });
    const response = await request(app).get("/protected").set(headers);

    expect(response.status).toBe(401);
    expect(response.body.error).toMatch(/expired/i);
  });
});