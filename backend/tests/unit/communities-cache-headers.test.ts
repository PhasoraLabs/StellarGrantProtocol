import express from "express";
import request from "supertest";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  buildCommunitiesRouter,
  PUBLIC_COMMUNITY_CACHE_CONTROL,
} from "../../src/routes/communities";

describe("community response Cache-Control headers (#1613)", () => {
  let communityRepo: { findAndCount: ReturnType<typeof vi.fn>; findOne: ReturnType<typeof vi.fn> };
  let grantRepo: { findAndCount: ReturnType<typeof vi.fn> };
  let app: express.Express;

  beforeEach(() => {
    communityRepo = {
      findAndCount: vi.fn(async () => [[{ id: 1, name: "C1", featured: false }], 1]),
      findOne: vi.fn(async ({ where }: any) => (where.id === 1 ? { id: 1, name: "C1" } : null)),
    };
    grantRepo = { findAndCount: vi.fn(async () => [[], 0]) };
    const rbacService = { hasPermission: vi.fn(), hasAnyPermission: vi.fn() } as any;
    app = express();
    app.use(express.json());
    app.use(
      "/communities",
      buildCommunitiesRouter(communityRepo as any, grantRepo as any, { find: vi.fn() } as any, rbacService),
    );
  });

  it("uses a short public cache with stale-while-revalidate", () => {
    expect(PUBLIC_COMMUNITY_CACHE_CONTROL).toBe("public, max-age=60, stale-while-revalidate=300");
  });

  it("sets Cache-Control on the community listing", async () => {
    const res = await request(app).get("/communities");

    expect(res.status).toBe(200);
    expect(res.headers["cache-control"]).toBe(PUBLIC_COMMUNITY_CACHE_CONTROL);
  });

  it("sets Cache-Control on a community's grant listing", async () => {
    const res = await request(app).get("/communities/1/grants");

    expect(res.status).toBe(200);
    expect(res.headers["cache-control"]).toBe(PUBLIC_COMMUNITY_CACHE_CONTROL);
  });

  it("does not cache 404 responses", async () => {
    const res = await request(app).get("/communities/99/grants");

    expect(res.status).toBe(404);
    expect(res.headers["cache-control"]).toBeUndefined();
  });

  it("does not cache validation errors", async () => {
    const res = await request(app).get("/communities?page=0");

    expect(res.status).toBe(400);
    expect(res.headers["cache-control"]).toBeUndefined();
  });

  it("does not cache server errors", async () => {
    communityRepo.findAndCount.mockRejectedValueOnce(new Error("db down"));
    app.use((_err: unknown, _req: express.Request, res: express.Response, _next: express.NextFunction) => {
      res.status(500).json({ error: "internal" });
    });

    const res = await request(app).get("/communities");

    expect(res.status).toBe(500);
    expect(res.headers["cache-control"]).toBeUndefined();
  });
});
