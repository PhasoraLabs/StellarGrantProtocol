import { afterEach, describe, expect, it, vi } from "vitest";
import { FindOperator } from "typeorm";
import { NonceReplayError, NonceService } from "../../src/services/nonce-service";

function setupRepo() {
  const rows = new Map<string, Date>();
  const insert = vi.fn(async (row: { nonce: string; expiresAt: Date }) => {
    if (rows.has(row.nonce)) {
      throw Object.assign(new Error("duplicate key value"), { code: "23505" });
    }
    rows.set(row.nonce, row.expiresAt);
  });
  const del = vi.fn(async (criteria: { expiresAt?: any }) => {
    const before = criteria.expiresAt?.value as Date | undefined;
    let affected = 0;
    for (const [nonce, expiresAt] of rows) {
      if (before && expiresAt < before) {
        rows.delete(nonce);
        affected += 1;
      }
    }
    return { affected, raw: [] };
  });
  return {
    rows,
    insert,
    del,
    repo: { insert, delete: del } as any,
  };
}

describe("NonceService.consume (#1581)", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("accepts a unique nonce once and reserves it for 24 hours", async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-12-17T00:00:00Z"));
    const { rows, insert, repo } = setupRepo();
    const service = new NonceService(repo);

    await expect(service.consume("nonce-1")).resolves.toBeUndefined();

    expect(insert).toHaveBeenCalledWith({
      nonce: "nonce-1",
      expiresAt: new Date("2026-12-18T00:00:00Z"),
    });
    expect(rows.get("nonce-1")).toEqual(new Date("2026-12-18T00:00:00Z"));
    await expect(service.consume("nonce-1")).rejects.toBeInstanceOf(NonceReplayError);
  });

  it.each([
    ["23505", undefined],
    ["SQLITE_CONSTRAINT", undefined],
    [undefined, "duplicate key violates UNIQUE constraint"],
  ])("rejects a replay flagged with code %s or message %s", async (code, message) => {
    const error = Object.assign(new Error(message ?? "duplicate"), code ? { code } : {});
    const insert = vi.fn().mockRejectedValue(error);
    const service = new NonceService({ insert } as any);

    const thrown = await service.consume("replayed-nonce").catch((err) => err);

    expect(thrown).toBeInstanceOf(NonceReplayError);
    expect(thrown).toMatchObject({
      name: "NonceReplayError",
      nonce: "replayed-nonce",
      message: "Signature nonce has already been used",
    });
  });

  it("propagates storage errors that are not uniqueness violations", async () => {
    const insert = vi.fn().mockRejectedValue(Object.assign(new Error("db down"), { code: "ECONNREFUSED" }));
    const service = new NonceService({ insert } as any);

    await expect(service.consume("nonce-1")).rejects.toThrow("db down");
  });

  it("still rejects a nonce whose reservation has expired but has not been purged", async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-12-17T00:00:00Z"));
    const service = new NonceService(setupRepo().repo);

    await service.consume("expired-nonce");
    vi.setSystemTime(new Date("2026-12-19T00:00:00Z"));

    await expect(service.consume("expired-nonce")).rejects.toBeInstanceOf(NonceReplayError);
  });

  it("allows a nonce to be consumed again after its expired reservation is purged", async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-12-17T00:00:00Z"));
    const { rows, del, repo } = setupRepo();
    const service = new NonceService(repo);

    await service.consume("expired-nonce");
    vi.setSystemTime(new Date("2026-12-17T12:00:00Z"));
    await service.consume("active-nonce");
    await expect(service.consume("expired-nonce")).rejects.toBeInstanceOf(NonceReplayError);

    await expect(service.purgeExpiredNonces(new Date("2026-12-18T06:00:00Z"))).resolves.toBe(1);
    expect(del.mock.calls[0][0].expiresAt).toBeInstanceOf(FindOperator);
    expect(del.mock.calls[0][0].expiresAt.type).toBe("lessThan");
    expect(rows.has("expired-nonce")).toBe(false);

    await expect(service.consume("expired-nonce")).resolves.toBeUndefined();
    await expect(service.consume("active-nonce")).rejects.toBeInstanceOf(NonceReplayError);
  });
});
