/**
 * Integration tests for milestone-comments route.
 *
 * Covers:
 *  - GET /milestones/:id/comments  — empty state, ordered listing
 *  - POST /milestones/:id/comments — creation, HTML/script sanitization,
 *                                    threaded replies, invalid parentCommentId
 *  - DELETE /milestones/:id/comments/:commentId — admin moderation,
 *                                                  non-admin rejection
 *  - 404 responses for unknown milestones
 */

import request from "supertest";
import { beforeAll, afterAll, describe, expect, it } from "vitest";
import { DataSource } from "typeorm";
import { Keypair } from "@stellar/stellar-sdk";
import { createApp } from "../../src/app";
import { buildDataSource } from "../../src/db/data-source";
import { MockSorobanContractClient } from "../../src/soroban/mock-client";
import { env } from "../../src/config/env";
import { SignatureService } from "../../src/services/signature-service";
import { Milestone } from "../../src/entities/Milestone";

describe("milestone-comments integration", () => {
  let dataSource: DataSource;
  let app: ReturnType<typeof createApp>;
  let milestoneId: number;

  const sorobanClient = new MockSorobanContractClient();
  const signatureService = new SignatureService();

  // Save original admin list so we can restore it after the suite.
  const originalAdminAddresses = [...env.adminAddresses];

  // A real keypair so we can produce valid admin signatures.
  const adminKey = Keypair.random();
  const adminAddress = adminKey.publicKey();
  // A regular author address.
  const authorAddress = "GAUTHOR00000000000000000000000000000000000000000000000000000";
  const anotherAddress = "GOTHER000000000000000000000000000000000000000000000000000000";

  /** Build signed admin headers for a DELETE request on the given path. */
  const adminHeaders = (deletePath: string) => {
    const nonce = `integ-${Date.now()}-${Math.random().toString(36).slice(2)}`;
    const timestamp = Date.now();
    const message = signatureService.buildAdminIntentMessage({
      address: adminAddress,
      nonce,
      timestamp,
      action: `DELETE:${deletePath}`,
    });
    return {
      "x-admin-address": adminAddress,
      "x-admin-nonce": nonce,
      "x-admin-timestamp": String(timestamp),
      "x-admin-signature": adminKey
        .sign(Buffer.from(message, "utf8"))
        .toString("base64"),
    };
  };

  beforeAll(async () => {
    // Register our test address as a platform admin.
    env.adminAddresses = [adminAddress];

    dataSource = buildDataSource("sqljs://memory");
    await dataSource.initialize();
    app = createApp(dataSource, sorobanClient);

    // Seed grant data via the sync path so milestones are created too.
    await request(app).get("/grants");

    // Find an existing milestone from the seeded grants.
    const milestone = await dataSource
      .getRepository(Milestone)
      .findOne({ where: { grantId: 1 } });

    if (!milestone) {
      throw new Error("No milestone found for grantId=1 — seed data missing");
    }
    milestoneId = milestone.id;
  });

  afterAll(async () => {
    env.adminAddresses = originalAdminAddresses;
    if (dataSource?.isInitialized) {
      await dataSource.destroy();
    }
  });

  // ── Empty state ────────────────────────────────────────────────────────────

  it("returns an empty array when a milestone has no comments", async () => {
    const res = await request(app).get(`/milestones/${milestoneId}/comments`);
    expect(res.status).toBe(200);
    expect(res.body.data).toEqual([]);
  });

  // ── 404 for unknown milestone ──────────────────────────────────────────────

  it("returns 404 when the milestone does not exist (GET)", async () => {
    const res = await request(app).get("/milestones/999999/comments");
    expect(res.status).toBe(404);
    expect(res.body.error).toMatch(/not found/i);
  });

  it("returns 404 when the milestone does not exist (POST)", async () => {
    const res = await request(app)
      .post("/milestones/999999/comments")
      .send({ content: "hello", authorAddress });
    expect(res.status).toBe(404);
    expect(res.body.error).toMatch(/not found/i);
  });

  // ── Comment creation ───────────────────────────────────────────────────────

  it("creates a comment and returns it with 201", async () => {
    const res = await request(app)
      .post(`/milestones/${milestoneId}/comments`)
      .send({ content: "First comment", authorAddress });

    expect(res.status).toBe(201);
    expect(res.body.data).toMatchObject({
      milestoneId,
      content: "First comment",
      authorAddress,
      parentCommentId: null,
    });
    expect(typeof res.body.data.id).toBe("number");
  });

  it("validates required fields — rejects an empty content", async () => {
    const res = await request(app)
      .post(`/milestones/${milestoneId}/comments`)
      .send({ content: "", authorAddress });

    expect(res.status).toBe(400);
  });

  it("validates required fields — rejects missing authorAddress", async () => {
    const res = await request(app)
      .post(`/milestones/${milestoneId}/comments`)
      .send({ content: "No address" });

    expect(res.status).toBe(400);
  });

  // ── HTML / script sanitization ─────────────────────────────────────────────

  it("escapes HTML tags in comment content before persisting", async () => {
    const malicious = '<script>alert("xss")</script>';
    const res = await request(app)
      .post(`/milestones/${milestoneId}/comments`)
      .send({ content: malicious, authorAddress });

    expect(res.status).toBe(201);
    // The raw script tag must not appear verbatim in the stored content.
    expect(res.body.data.content).not.toContain("<script>");
    // Angle brackets are HTML-escaped.
    expect(res.body.data.content).toContain("&lt;script&gt;");
  });

  it("escapes angle brackets from arbitrary HTML markup", async () => {
    const html = '<b>bold</b> & "quoted"';
    const res = await request(app)
      .post(`/milestones/${milestoneId}/comments`)
      .send({ content: html, authorAddress });

    expect(res.status).toBe(201);
    expect(res.body.data.content).not.toContain("<b>");
    expect(res.body.data.content).toContain("&lt;b&gt;");
    expect(res.body.data.content).toContain("&amp;");
    expect(res.body.data.content).toContain("&quot;");
  });

  // ── Threaded replies ───────────────────────────────────────────────────────

  it("creates a threaded reply with a valid parentCommentId", async () => {
    // First create the parent comment.
    const parent = await request(app)
      .post(`/milestones/${milestoneId}/comments`)
      .send({ content: "Parent comment", authorAddress });
    expect(parent.status).toBe(201);

    const reply = await request(app)
      .post(`/milestones/${milestoneId}/comments`)
      .send({
        content: "Reply to parent",
        authorAddress: anotherAddress,
        parentCommentId: parent.body.data.id,
      });

    expect(reply.status).toBe(201);
    expect(reply.body.data.parentCommentId).toBe(parent.body.data.id);
  });

  it("rejects a parentCommentId that belongs to a different milestone", async () => {
    // Find a second milestone to use for the cross-milestone test.
    const otherMilestone = await dataSource
      .getRepository(Milestone)
      .findOne({ where: { grantId: 2 } });

    if (!otherMilestone || otherMilestone.id === milestoneId) {
      // If there's no distinct second milestone we skip gracefully.
      return;
    }

    // Create a comment on the other milestone.
    const other = await request(app)
      .post(`/milestones/${otherMilestone.id}/comments`)
      .send({ content: "Comment on other milestone", authorAddress });
    expect(other.status).toBe(201);

    // Try to reference it as a parent in the first milestone — must be rejected.
    const res = await request(app)
      .post(`/milestones/${milestoneId}/comments`)
      .send({
        content: "Cross-milestone reply",
        authorAddress,
        parentCommentId: other.body.data.id,
      });

    expect(res.status).toBe(400);
    expect(res.body.error).toMatch(/parentCommentId/i);
  });

  it("rejects a parentCommentId that does not exist", async () => {
    const res = await request(app)
      .post(`/milestones/${milestoneId}/comments`)
      .send({
        content: "Reply to ghost",
        authorAddress,
        parentCommentId: 999999,
      });

    expect(res.status).toBe(400);
    expect(res.body.error).toMatch(/parentCommentId/i);
  });

  // ── Listing and ordering ───────────────────────────────────────────────────

  it("returns comments ordered by createdAt ASC then id ASC", async () => {
    const list = await request(app).get(`/milestones/${milestoneId}/comments`);
    expect(list.status).toBe(200);

    const ids: number[] = list.body.data.map((c: { id: number }) => c.id);
    // Verify the ids are non-decreasing (insertion order preserved).
    for (let i = 1; i < ids.length; i++) {
      expect(ids[i]).toBeGreaterThanOrEqual(ids[i - 1]);
    }
  });

  // ── Admin deletion ─────────────────────────────────────────────────────────

  it("allows an admin to delete a comment", async () => {
    const created = await request(app)
      .post(`/milestones/${milestoneId}/comments`)
      .send({ content: "To be deleted", authorAddress });
    expect(created.status).toBe(201);
    const commentId: number = created.body.data.id;
    const deletePath = `/milestones/${milestoneId}/comments/${commentId}`;

    const deleted = await request(app)
      .delete(deletePath)
      .set(adminHeaders(deletePath));

    expect(deleted.status).toBe(200);
    expect(deleted.body.ok).toBe(true);

    // Confirm it is gone from the listing.
    const list = await request(app).get(`/milestones/${milestoneId}/comments`);
    const ids = list.body.data.map((c: { id: number }) => c.id);
    expect(ids).not.toContain(commentId);
  });

  it("rejects deletion without an admin address header", async () => {
    const created = await request(app)
      .post(`/milestones/${milestoneId}/comments`)
      .send({ content: "Should survive", authorAddress });
    expect(created.status).toBe(201);

    const res = await request(app).delete(
      `/milestones/${milestoneId}/comments/${created.body.data.id}`,
    );

    expect(res.status).toBe(401);
    expect(res.body.error).toMatch(/admin/i);
  });

  it("rejects deletion when a non-admin address is supplied", async () => {
    const created = await request(app)
      .post(`/milestones/${milestoneId}/comments`)
      .send({ content: "Should also survive", authorAddress });
    expect(created.status).toBe(201);

    // Send headers signed by a random keypair that is not in env.adminAddresses.
    const outsider = Keypair.random();
    const deletePath = `/milestones/${milestoneId}/comments/${created.body.data.id}`;
    const nonce = `outsider-${Date.now()}`;
    const timestamp = Date.now();
    const message = signatureService.buildAdminIntentMessage({
      address: outsider.publicKey(),
      nonce,
      timestamp,
      action: `DELETE:${deletePath}`,
    });
    const res = await request(app)
      .delete(deletePath)
      .set({
        "x-admin-address": outsider.publicKey(),
        "x-admin-nonce": nonce,
        "x-admin-timestamp": String(timestamp),
        "x-admin-signature": outsider
          .sign(Buffer.from(message, "utf8"))
          .toString("base64"),
      });

    expect(res.status).toBe(403);
  });

  it("returns 404 when deleting a comment that does not exist", async () => {
    const deletePath = `/milestones/${milestoneId}/comments/999999`;
    const res = await request(app)
      .delete(deletePath)
      .set(adminHeaders(deletePath));

    expect(res.status).toBe(404);
    expect(res.body.error).toMatch(/not found/i);
  });
});
