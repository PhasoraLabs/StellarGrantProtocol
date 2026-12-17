import { beforeEach, describe, expect, it, vi } from "vitest";
import { FindOperator } from "typeorm";
import { NonceService } from "../../src/services/nonce-service";

describe("NonceService.purgeExpiredNonces (#1612)", () => {
  const del = vi.fn();
  const repo = { delete: del } as any;

  beforeEach(() => {
    del.mockReset();
  });

  it("deletes rows that expired before the cutoff and returns the count", async () => {
    del.mockResolvedValue({ affected: 3, raw: [] });
    const before = new Date("2026-06-01T00:00:00Z");

    await expect(new NonceService(repo).purgeExpiredNonces(before)).resolves.toBe(3);

    expect(del).toHaveBeenCalledOnce();
    const op = del.mock.calls[0][0].expiresAt as FindOperator<Date>;
    expect(op).toBeInstanceOf(FindOperator);
    expect(op.type).toBe("lessThan");
    expect(op.value).toEqual(before);
  });

  it("returns 0 when nothing was deleted or the driver omits affected", async () => {
    del.mockResolvedValueOnce({ affected: 0, raw: [] });
    await expect(new NonceService(repo).purgeExpiredNonces(new Date())).resolves.toBe(0);

    del.mockResolvedValueOnce({ raw: [] });
    await expect(new NonceService(repo).purgeExpiredNonces(new Date())).resolves.toBe(0);
  });

  it("defaults the cutoff to now", async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-12-17T00:00:00Z"));
    try {
      del.mockResolvedValue({ affected: 1, raw: [] });
      await new NonceService(repo).purgeExpiredNonces();
      expect(del.mock.calls[0][0].expiresAt.value).toEqual(new Date("2026-12-17T00:00:00Z"));
    } finally {
      vi.useRealTimers();
    }
  });

  it("rejects an invalid cutoff without touching storage", async () => {
    await expect(new NonceService(repo).purgeExpiredNonces(new Date("nope"))).rejects.toBeInstanceOf(TypeError);
    expect(del).not.toHaveBeenCalled();
  });

  it("propagates storage errors", async () => {
    del.mockRejectedValue(new Error("db down"));
    await expect(new NonceService(repo).purgeExpiredNonces(new Date())).rejects.toThrow("db down");
  });
});
