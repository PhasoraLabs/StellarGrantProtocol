import express from "express";
import request from "supertest";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { FindOperator } from "typeorm";
import { buildMyDonationsRouter, parseIsoDateParam } from "../../src/routes/my-donations";
import { FeeCollection } from "../../src/entities/FeeCollection";
import { ExportService, sanitizeCsvValue } from "../../src/services/export-service";

const FUNDER = "GFUNDER";

const donations = [
  { id: 1, grantId: 1, funderAddress: FUNDER, token: "XLM", totalContribution: "10", createdAt: new Date("2026-01-05T10:00:00Z") },
  { id: 2, grantId: 2, funderAddress: FUNDER, token: "XLM", totalContribution: "20", createdAt: new Date("2026-01-31T23:30:00Z") },
  { id: 3, grantId: 1, funderAddress: FUNDER, token: "USDC", totalContribution: "30", createdAt: new Date("2026-02-15T00:00:00Z") },
  { id: 4, grantId: 2, funderAddress: FUNDER, token: "USDC", totalContribution: "40", createdAt: new Date("2026-03-01T12:00:00Z") },
];

/** Minimal evaluation of the TypeORM operators the route emits. */
function matchesCreatedAt(op: unknown, createdAt: Date): boolean {
  if (!(op instanceof FindOperator)) return true;
  const t = createdAt.getTime();
  switch (op.type) {
    case "between": {
      const [lo, hi] = op.value as unknown as Date[];
      return t >= lo.getTime() && t <= hi.getTime();
    }
    case "moreThanOrEqual":
      return t >= (op.value as Date).getTime();
    case "lessThanOrEqual":
      return t <= (op.value as Date).getTime();
    default:
      throw new Error(`unexpected operator ${op.type}`);
  }
}

describe("GET /my-donations date range and CSV export (#1611, #1614)", () => {
  let feeFind: ReturnType<typeof vi.fn>;
  let grantFind: ReturnType<typeof vi.fn>;
  let app: express.Express;

  beforeEach(() => {
    feeFind = vi.fn(async (opts: any) => {
      const rows = donations
        .filter((d) => !opts.where.token || d.token === opts.where.token)
        .filter((d) => matchesCreatedAt(opts.where.createdAt, d.createdAt))
        .sort((a, b) => b.createdAt.getTime() - a.createdAt.getTime());
      if (opts.select || opts.take === undefined) return rows;
      return rows.slice(opts.skip, opts.skip + opts.take);
    });
    grantFind = vi.fn(async () => [
      { id: 1, title: "=HYPERLINK(\"http://evil\")" },
      { id: 2, title: "Clean Water" },
    ]);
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

  describe("date range filter", () => {
    it("filters by an inclusive from/to range in the database query", async () => {
      const res = await request(app).get("/my-donations?from=2026-01-01&to=2026-01-31");

      expect(res.status).toBe(200);
      const op = feeFind.mock.calls[0][0].where.createdAt as FindOperator<Date>;
      expect(op).toBeInstanceOf(FindOperator);
      expect(op.type).toBe("between");
      expect(op.value).toEqual([
        new Date("2026-01-01T00:00:00.000Z"),
        new Date("2026-01-31T23:59:59.999Z"),
      ]);
      // The 23:30 donation on the 31st is included by the end-of-day `to`.
      expect(res.body.donations.map((d: any) => d.amount)).toEqual(["20", "10"]);
      expect(res.body.totals).toEqual({ XLM: "30" });
      expect(res.body.meta.total).toBe(2);
    });

    it("supports an open-ended from", async () => {
      const res = await request(app).get("/my-donations?from=2026-02-01T00:00:00Z");

      const op = feeFind.mock.calls[0][0].where.createdAt as FindOperator<Date>;
      expect(op.type).toBe("moreThanOrEqual");
      expect(res.body.totals).toEqual({ USDC: "70" });
    });

    it("supports an open-ended to with a UTC offset and combines with token", async () => {
      const res = await request(app).get(
        `/my-donations?to=${encodeURIComponent("2026-02-15T01:00:00+01:00")}&token=USDC`,
      );

      const where = feeFind.mock.calls[0][0].where;
      expect(where.token).toBe("USDC");
      expect(where.createdAt.type).toBe("lessThanOrEqual");
      expect(where.createdAt.value).toEqual(new Date("2026-02-15T00:00:00Z"));
      expect(res.body.totals).toEqual({ USDC: "30" });
    });

    it("omits the createdAt filter when no range is given", async () => {
      await request(app).get("/my-donations").expect(200);
      expect(feeFind.mock.calls[0][0].where).toEqual({ funderAddress: FUNDER });
    });

    it.each([
      ["from=yesterday"],
      ["from=2026-13-01"],
      ["from=2026-02-30"],
      ["to=2026-01-01T10:00:00"],
      ["to=1700000000"],
      ["from="],
      ["from=2026-02-01&to=2026-01-01"],
    ])("rejects invalid range %s with 400", async (qs) => {
      const res = await request(app).get(`/my-donations?${qs}`);

      expect(res.status).toBe(400);
      expect(res.body.error).toBe("Validation failed");
      expect(feeFind).not.toHaveBeenCalled();
    });

    it("accepts a same-day from/to range", async () => {
      const res = await request(app).get("/my-donations?from=2026-01-05&to=2026-01-05");
      expect(res.status).toBe(200);
      expect(res.body.totals).toEqual({ XLM: "10" });
    });
  });

  describe("parseIsoDateParam", () => {
    it("parses date-only values as UTC start or end of day", () => {
      expect(parseIsoDateParam("2026-03-01")).toEqual(new Date("2026-03-01T00:00:00.000Z"));
      expect(parseIsoDateParam("2026-03-01", true)).toEqual(new Date("2026-03-01T23:59:59.999Z"));
    });

    it("rejects non-ISO and impossible dates", () => {
      expect(parseIsoDateParam("03/01/2026")).toBeNull();
      expect(parseIsoDateParam("2025-02-29")).toBeNull();
    });
  });

  describe("CSV export", () => {
    it("returns the full filtered history as a CSV attachment", async () => {
      const res = await request(app).get("/my-donations?format=csv&from=2026-01-01&to=2026-01-31&limit=1");

      expect(res.status).toBe(200);
      expect(res.headers["content-type"]).toMatch(/^text\/csv/);
      expect(res.headers["content-disposition"]).toBe('attachment; filename="my-donations.csv"');
      expect(res.headers["cache-control"]).toBe("private, no-store");

      // Pagination is ignored for exports.
      expect(feeFind).toHaveBeenCalledTimes(1);
      expect(feeFind.mock.calls[0][0]).not.toHaveProperty("take");

      const lines = res.text.trim().split("\n");
      expect(lines[0]).toBe('"GrantId","GrantTitle","Token","Amount","CreatedAt"');
      expect(lines).toHaveLength(3);
      expect(lines[1]).toBe('"2","Clean Water","XLM","20","2026-01-31T23:30:00.000Z"');
    });

    it("neutralises spreadsheet formula injection in exported values", async () => {
      const res = await request(app).get("/my-donations?format=csv&token=USDC");

      expect(res.status).toBe(200);
      expect(res.text).toContain(`"'=HYPERLINK(""http://evil"")"`);
      expect(res.text).not.toMatch(/(^|,)"=/m);
    });

    it("exports only the CSV header when there are no donations", async () => {
      const res = await request(app).get("/my-donations?format=csv&from=2030-01-01");

      expect(res.status).toBe(200);
      expect(res.text.trim()).toBe('"GrantId","GrantTitle","Token","Amount","CreatedAt"');
      expect(grantFind).not.toHaveBeenCalled();
    });

    it("uses the injected ExportService", async () => {
      const exportDonationsCsv = vi.fn(() => "custom");
      const customApp = express();
      customApp.use(
        "/my-donations",
        buildMyDonationsRouter(
          { getRepository: (e: unknown) => (e === FeeCollection ? { find: feeFind } : { find: grantFind }) } as any,
          (req: any, _res, next) => {
            req.user = { stellarAddress: FUNDER };
            next();
          },
          { exportDonationsCsv },
        ),
      );

      const res = await request(customApp).get("/my-donations?format=csv").expect(200);
      expect(res.text).toBe("custom");
      expect(exportDonationsCsv).toHaveBeenCalledWith(
        expect.arrayContaining([expect.objectContaining({ grantId: 2, grantTitle: "Clean Water", amount: "40" })]),
      );
    });

    it("rejects unknown formats", async () => {
      const res = await request(app).get("/my-donations?format=xml");
      expect(res.status).toBe(400);
      expect(feeFind).not.toHaveBeenCalled();
    });

    it("still requires authentication", async () => {
      const unauthApp = express();
      unauthApp.use(
        "/my-donations",
        buildMyDonationsRouter({ getRepository: () => ({ find: feeFind }) } as any, (_req, _res, next) => next()),
      );
      await request(unauthApp).get("/my-donations?format=csv").expect(401);
      expect(feeFind).not.toHaveBeenCalled();
    });
  });
});

describe("ExportService.exportDonationsCsv sanitization", () => {
  it.each(["=1+1", "+1", "-1", "@SUM(A1)", "\tx", "\rx"])("prefixes %j with a quote", (v) => {
    expect(sanitizeCsvValue(v)).toBe(`'${v}`);
  });

  it("leaves safe values and formats dates/nulls", () => {
    expect(sanitizeCsvValue("Clean Water")).toBe("Clean Water");
    expect(sanitizeCsvValue(null)).toBe("");
    expect(sanitizeCsvValue(new Date("2026-01-01T00:00:00Z"))).toBe("2026-01-01T00:00:00.000Z");
  });

  it("writes a header even with no rows", () => {
    expect(new ExportService().exportDonationsCsv([])).toBe(
      '"GrantId","GrantTitle","Token","Amount","CreatedAt"',
    );
  });
});
