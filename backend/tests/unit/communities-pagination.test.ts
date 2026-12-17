import express from "express";
import request from "supertest";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { buildCommunitiesRouter } from "../../src/routes/communities";
import { DEFAULT_LIMIT, MAX_LIMIT } from "../../src/utils/pagination";

describe("GET /communities pagination (#1603)", () => {
  const communities = Array.from({ length: 5 }, (_, i) => ({
    id: i + 1,
    name: `Community ${i + 1}`,
    featured: false,
  }));

  let findAndCount: ReturnType<typeof vi.fn>;
  let app: express.Express;

  beforeEach(() => {
    findAndCount = vi.fn(async (opts: { skip: number; take: number }) => [
      communities.slice(opts.skip, opts.skip + opts.take),
      communities.length,
    ]);
    const rbacService = { hasPermission: vi.fn(), hasAnyPermission: vi.fn() } as any;
    app = express();
    app.use(express.json());
    app.use(
      "/communities",
      buildCommunitiesRouter({ findAndCount } as any, {} as any, {} as any, rbacService),
    );
  });

  it("uses default page and limit", async () => {
    const res = await request(app).get("/communities");

    expect(res.status).toBe(200);
    expect(findAndCount).toHaveBeenCalledWith({
      order: { featured: "DESC", name: "ASC" },
      skip: 0,
      take: DEFAULT_LIMIT,
    });
    expect(res.body.data).toHaveLength(5);
    expect(res.body.meta).toEqual({
      total: 5,
      page: 1,
      limit: DEFAULT_LIMIT,
      totalPages: 1,
      hasNextPage: false,
      hasPrevPage: false,
    });
  });

  it("returns the requested page with total counts", async () => {
    const res = await request(app).get("/communities?page=2&limit=2");

    expect(res.status).toBe(200);
    expect(findAndCount).toHaveBeenCalledWith(expect.objectContaining({ skip: 2, take: 2 }));
    expect(res.body.data.map((c: { id: number }) => c.id)).toEqual([3, 4]);
    expect(res.body.meta).toMatchObject({
      total: 5,
      page: 2,
      limit: 2,
      totalPages: 3,
      hasNextPage: true,
      hasPrevPage: true,
    });
  });

  it.each([
    ["page=0"],
    ["page=-1"],
    ["page=abc"],
    ["limit=0"],
    [`limit=${MAX_LIMIT + 1}`],
    ["limit=1.5"],
  ])("rejects invalid query %s with 400", async (qs) => {
    const res = await request(app).get(`/communities?${qs}`);

    expect(res.status).toBe(400);
    expect(res.body.error).toBe("Validation failed");
    expect(findAndCount).not.toHaveBeenCalled();
  });
});
