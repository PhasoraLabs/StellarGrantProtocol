import express from "express";
import request from "supertest";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { buildMyDonationsRouter } from "../../src/routes/my-donations";
import { FeeCollection } from "../../src/entities/FeeCollection";
import { DEFAULT_LIMIT, MAX_LIMIT } from "../../src/utils/pagination";

const FUNDER = "GFUNDER";

describe("GET /my-donations pagination and validation (#1605, #1606)", () => {
  const donations = Array.from({ length: 5 }, (_, i) => ({
    id: i + 1,
    grantId: (i % 2) + 1,
    funderAddress: FUNDER,
    token: i < 3 ? "XLM" : "USDC",
    totalContribution: String((i + 1) * 10),
    createdAt: new Date(2026, 0, i + 1),
  }));

  let feeFind: ReturnType<typeof vi.fn>;
  let grantFind: ReturnType<typeof vi.fn>;
  let app: express.Express;

  beforeEach(() => {
    feeFind = vi.fn(async (opts: any) => {
      const rows = donations.filter((d) => !opts.where.token || d.token === opts.where.token);
      if (opts.select) return rows;
      return rows.slice(opts.skip, opts.skip + opts.take);
    });
    grantFind = vi.fn(async () => [{ id: 1, title: "G1" }, { id: 2, title: "G2" }]);
    const dataSource = {
      getRepository: (entity: unknown) =>
        entity === FeeCollection ? { find: feeFind } : { find: grantFind },
    } as any;
    const auth = (req: any, _res: any, next: any) => {
      req.user = { stellarAddress: FUNDER };
      next();
    };
    app = express();
    app.use("/my-donations", buildMyDonationsRouter(dataSource, auth));
  });

  it("paginates with default limit and returns totals across all pages", async () => {
    const res = await request(app).get("/my-donations?limit=2");

    expect(res.status).toBe(200);
    expect(feeFind.mock.calls[0][0]).toMatchObject({
      where: { funderAddress: FUNDER },
      skip: 0,
      take: 2,
    });
    expect(res.body.donations).toHaveLength(2);
    expect(res.body.totals).toEqual({ XLM: "60", USDC: "90" });
    expect(res.body.meta).toEqual({
      total: 5,
      page: 1,
      limit: 2,
      totalPages: 3,
      hasNextPage: true,
      hasPrevPage: false,
      offset: 0,
    });
  });

  it("uses DEFAULT_LIMIT when no limit is given", async () => {
    await request(app).get("/my-donations").expect(200);
    expect(feeFind.mock.calls[0][0]).toMatchObject({ skip: 0, take: DEFAULT_LIMIT });
  });

  it("supports page and offset params", async () => {
    const byPage = await request(app).get("/my-donations?page=3&limit=2");
    expect(feeFind.mock.calls[0][0]).toMatchObject({ skip: 4, take: 2 });
    expect(byPage.body.meta).toMatchObject({ page: 3, offset: 4, hasNextPage: false });

    feeFind.mockClear();
    const byOffset = await request(app).get("/my-donations?offset=2&limit=2");
    expect(feeFind.mock.calls[0][0]).toMatchObject({ skip: 2, take: 2 });
    expect(byOffset.body.meta).toMatchObject({ page: 2, offset: 2 });
  });

  it("applies the token filter to the page and totals", async () => {
    const res = await request(app).get("/my-donations?token=USDC");

    expect(res.status).toBe(200);
    expect(feeFind.mock.calls[0][0].where).toEqual({ funderAddress: FUNDER, token: "USDC" });
    expect(res.body.totals).toEqual({ USDC: "90" });
    expect(res.body.meta.total).toBe(2);
  });

  it("skips the grant lookup when there are no donations on the page", async () => {
    const res = await request(app).get("/my-donations?page=10");

    expect(res.status).toBe(200);
    expect(res.body.donations).toEqual([]);
    expect(grantFind).not.toHaveBeenCalled();
  });

  it.each([
    ["limit=0"],
    [`limit=${MAX_LIMIT + 1}`],
    ["limit=abc"],
    ["page=0"],
    ["page=1.5"],
    ["offset=-1"],
    ["page=1&offset=0"],
    ["token="],
    ["token=bad%20token"],
    [`token=${"X".repeat(31)}`],
  ])("rejects invalid query %s with 400", async (qs) => {
    const res = await request(app).get(`/my-donations?${qs}`);

    expect(res.status).toBe(400);
    expect(res.body.error).toBe("Validation failed");
    expect(res.body.details.length).toBeGreaterThan(0);
    expect(feeFind).not.toHaveBeenCalled();
  });

  it("validates the query, then returns 401 when the caller is unauthenticated", async () => {
    const unauthApp = express();
    unauthApp.use(
      "/my-donations",
      buildMyDonationsRouter({ getRepository: () => ({ find: feeFind }) } as any, (_req, _res, next) => next()),
    );
    await request(unauthApp).get("/my-donations?limit=0").expect(400);
    await request(unauthApp).get("/my-donations").expect(401);
  });
});
