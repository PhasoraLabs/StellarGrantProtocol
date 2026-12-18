import express from "express";
import request from "supertest";
import { afterAll, beforeAll, beforeEach, describe, expect, it } from "vitest";
import { DataSource } from "typeorm";
import { buildDataSource } from "../../src/db/data-source";
import { Grant } from "../../src/entities/Grant";
import { GrantView } from "../../src/entities/GrantView";
import { buildAnalyticsRouter } from "../../src/routes/analytics";

describe("Analytics route integration", () => {
  let dataSource: DataSource;
  let app: express.Express;
  const recipient = "GBRPYHIL2C2WBO36G6UIGR2PA4M3TQ7VOY3RTMAL4LRRA67ZOHQ65SZD";

  beforeAll(async () => {
    dataSource = buildDataSource("sqljs://memory");
    await dataSource.initialize();
    await dataSource.getRepository(Grant).save({
      id: 1,
      title: "Analytics test grant",
      status: "active",
      owner: recipient,
      recipient,
      totalAmount: "1000",
    });
    app = express();
    app.use(express.json());
    app.use("/analytics", buildAnalyticsRouter(
      dataSource.getRepository(Grant),
      dataSource.getRepository(GrantView),
    ));
  });

  beforeEach(async () => {
    await dataSource.getRepository(GrantView).clear();
  });

  afterAll(async () => {
    if (dataSource?.isInitialized) await dataSource.destroy();
  });

  const addViews = async () => {
    const createdAt = new Date(Date.now() - 1_000);
    const today = createdAt.toISOString().slice(0, 10);
    const bucket = today.replace(/-/g, "");
    await dataSource.getRepository(GrantView).save([
      { grantId: 1, viewerKey: "viewer-a", hourBucket: `${bucket}01`, createdAt },
      { grantId: 1, viewerKey: "viewer-a", hourBucket: `${bucket}02`, createdAt },
      { grantId: 1, viewerKey: "viewer-b", hourBucket: `${bucket}03`, createdAt },
    ]);
    return today;
  };

  it("returns total and unique viewer summary metrics with a daily breakdown", async () => {
    const today = await addViews();
    const response = await request(app)
      .get("/analytics/grants/1?period=month")
      .set("x-user-address", recipient)
      .expect(200);

    expect(response.body.data).toMatchObject({
      grantId: 1,
      period: "month",
      totalViews: 3,
      uniqueViewers: 2,
      breakdown: [{ date: today, count: 3 }],
    });
  });

  it("exports CSV with a content type and date/count header", async () => {
    const today = await addViews();
    const response = await request(app)
      .get("/analytics/grants/1?period=month&format=csv")
      .set("x-user-address", recipient)
      .expect(200);

    expect(response.headers["content-type"]).toMatch(/text\/csv/);
    expect(response.headers["content-disposition"]).toContain("grant-1-analytics.csv");
    expect(response.text).toBe(`date,count\n${today},3`);
  });

  it("rejects invalid date ranges and unsupported query parameters", async () => {
    await request(app)
      .get("/analytics/grants/1?from=2026-12-19&to=2026-12-18")
      .set("x-user-address", recipient)
      .expect(400);

    await request(app)
      .get("/analytics/grants/1?period=year")
      .set("x-user-address", recipient)
      .expect(400);
  });
});