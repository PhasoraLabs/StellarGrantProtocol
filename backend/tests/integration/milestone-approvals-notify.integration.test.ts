import express from "express";
import request from "supertest";
import { Keypair } from "@stellar/stellar-sdk";
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { DataSource } from "typeorm";
import { buildDataSource } from "../../src/db/data-source";
import { Grant } from "../../src/entities/Grant";
import { MilestoneApproval } from "../../src/entities/MilestoneApproval";
import { UsedNonce } from "../../src/entities/UsedNonce";
import { User } from "../../src/entities/User";
import { buildSignedUserAuth } from "../../src/middlewares/signed-user-auth";
import { buildMilestoneApprovalNotifyRouter } from "../../src/routes/milestone-approvals-notify";
import { SignatureService } from "../../src/services/signature-service";
import { NonceService } from "../../src/services/nonce-service";
import { WebhookDispatcher } from "../../src/services/webhook-dispatcher";
import { signedUserHeaders } from "../helpers/sign-user";

describe("Milestone approval notification integration", () => {
  let dataSource: DataSource;
  let app: express.Express;
  const reviewer = Keypair.random();
  const routePath = "/milestone_approvals_notify/notify";
  const dispatch = vi.fn(async () => undefined);

  beforeAll(async () => {
    dataSource = buildDataSource("sqljs://memory");
    await dataSource.initialize();
    const approvalRepo = dataSource.getRepository(MilestoneApproval);
    const grantRepo = dataSource.getRepository(Grant);
    const userRepo = dataSource.getRepository(User);
    app = express();
    app.use(express.json());
    app.use(
      "/milestone_approvals_notify",
      buildSignedUserAuth(new SignatureService(), new NonceService(dataSource.getRepository(UsedNonce))),
      buildMilestoneApprovalNotifyRouter(
        approvalRepo,
        grantRepo,
        userRepo,
        { dispatch } as unknown as WebhookDispatcher,
      ),
    );
    app.use((err: Error, _req: express.Request, res: express.Response, _next: express.NextFunction) => {
      res.status((err as Error & { statusCode?: number }).statusCode ?? 500).json({ error: err.message });
    });
  });

  beforeEach(async () => {
    dispatch.mockClear();
    await dataSource.getRepository(MilestoneApproval).clear();
    await dataSource.getRepository(Grant).save({
      id: 1,
      title: "Notification test grant",
      status: "active",
      owner: reviewer.publicKey(),
      recipient: reviewer.publicKey(),
      totalAmount: "1000",
    });
  });

  afterAll(async () => {
    if (dataSource?.isInitialized) await dataSource.destroy();
  });

  const validPayload = () => ({
    grantId: 1,
    milestoneIdx: 0,
    reviewerStellarAddress: reviewer.publicKey(),
    approved: true,
  });

  it("persists a valid signed approval and dispatches its alert", async () => {
    const response = await request(app)
      .post(routePath)
      .set(signedUserHeaders(reviewer, "POST", routePath))
      .send(validPayload())
      .expect(200);

    expect(response.body.data.reviewerStellarAddress).toBe(reviewer.publicKey());
    expect(dispatch).toHaveBeenCalledOnce();
    expect(await dataSource.getRepository(MilestoneApproval).count()).toBe(1);
  });

  it("rejects unsigned requests and malformed signed payloads", async () => {
    await request(app).post(routePath).send(validPayload()).expect(401);
    expect(await dataSource.getRepository(MilestoneApproval).count()).toBe(0);

    await request(app)
      .post(routePath)
      .set(signedUserHeaders(reviewer, "POST", routePath))
      .send({ ...validPayload(), milestoneIdx: -1 })
      .expect(400);
    expect(await dataSource.getRepository(MilestoneApproval).count()).toBe(0);
  });
});