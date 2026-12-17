import express from "express";
import request from "supertest";
import { In } from "typeorm";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { buildEventsRouter } from "../../src/routes/events";
import { DEFAULT_LIMIT, MAX_LIMIT } from "../../src/utils/pagination";

describe("GET /events pagination (#1604)", () => {
  const events = Array.from({ length: 3 }, (_, i) => ({
    id: 3 - i,
    type: "grant_funded",
    entityType: "grant",
    entityId: 7,
    actorAddress: "GABC",
    timestamp: new Date("2026-01-01T00:00:00Z"),
    data: { n: i },
  }));

  let findAndCount: ReturnType<typeof vi.fn>;
  let app: express.Express;

  beforeEach(() => {
    findAndCount = vi.fn(async (opts: { skip: number; take: number }) => [
      events.slice(opts.skip, opts.skip + opts.take),
      events.length,
    ]);
    app = express();
    app.use("/events", buildEventsRouter({ findAndCount } as any));
  });

  it("returns paginated JSON history when page/limit are supplied", async () => {
    const res = await request(app).get("/events?page=1&limit=2");

    expect(res.status).toBe(200);
    expect(res.headers["content-type"]).toMatch(/application\/json/);
    const call = findAndCount.mock.calls[0][0];
    expect(call).toMatchObject({ order: { id: "DESC" }, skip: 0, take: 2 });
    expect(call.where.type).toEqual(In(expect.any(Array)));
    expect(call.where.entityId).toBeUndefined();
    expect(res.body.data).toHaveLength(2);
    expect(res.body.data[0]).toMatchObject({ id: 3, grantId: 7, type: "grant_funded" });
    expect(res.body.meta).toEqual({
      total: 3,
      page: 1,
      limit: 2,
      totalPages: 2,
      hasNextPage: true,
      hasPrevPage: false,
    });
  });

  it("applies default limit and the grantId filter", async () => {
    const res = await request(app).get("/events?page=2&grantId=7");

    expect(res.status).toBe(200);
    const call = findAndCount.mock.calls[0][0];
    expect(call).toMatchObject({ skip: DEFAULT_LIMIT, take: DEFAULT_LIMIT });
    expect(call.where).toMatchObject({ entityId: 7, entityType: "grant" });
    expect(res.body.meta).toMatchObject({ page: 2, limit: DEFAULT_LIMIT, hasPrevPage: true });
  });

  it.each([
    ["page=0"],
    ["page=x"],
    ["limit=0"],
    [`limit=${MAX_LIMIT + 1}`],
    ["grantId=-3"],
    ["grantId=abc"],
  ])("rejects invalid query %s with 400", async (qs) => {
    const res = await request(app).get(`/events?${qs}`);

    expect(res.status).toBe(400);
    expect(res.body.error).toBe("Validation failed");
    expect(findAndCount).not.toHaveBeenCalled();
  });
});
