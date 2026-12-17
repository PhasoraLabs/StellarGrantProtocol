import { describe, expect, it, vi } from "vitest";
import { ConfigService } from "../../src/services/config-service";

const KEY = "platform_fee_percentage";

/** In-memory stand-in for the PlatformConfig repository. */
function setup(initial?: string) {
  const rows = new Map<string, { key: string; value: string }>();
  if (initial !== undefined) rows.set(KEY, { key: KEY, value: initial });
  const repo = {
    findOne: vi.fn(async ({ where }: { where: { key: string } }) => rows.get(where.key) ?? null),
    create: vi.fn((row: { key: string }) => ({ ...row })),
    save: vi.fn(async (row: { key: string; value: string }) => {
      rows.set(row.key, row);
      return row;
    }),
  };
  return { repo, rows, service: new ConfigService(repo as any) };
}

describe("ConfigService (#1575)", () => {
  it("defaults to 0 when the fee key is missing, without writing it", async () => {
    const { service, repo } = setup();
    await expect(service.getFeePercentage()).resolves.toBe(0);
    expect(repo.findOne).toHaveBeenCalledWith({ where: { key: KEY } });
    expect(repo.save).not.toHaveBeenCalled();
  });

  it("parses the stored string into a number", async () => {
    await expect(setup("2.5").service.getFeePercentage()).resolves.toBe(2.5);
  });

  it("creates the row when setting a missing key", async () => {
    const { service, repo } = setup();
    await service.setFeePercentage(1.25);
    expect(repo.create).toHaveBeenCalledWith({ key: KEY });
    expect(repo.save).toHaveBeenCalledWith({ key: KEY, value: "1.25" });
  });

  it("updates the existing row instead of creating another", async () => {
    const { service, repo, rows } = setup("2.5");
    const existing = rows.get(KEY);
    await service.setFeePercentage(3);
    expect(repo.create).not.toHaveBeenCalled();
    expect(repo.save.mock.calls[0][0]).toBe(existing);
    expect(rows.get(KEY)?.value).toBe("3");
  });

  it.each([0, 0.01, 100])("round-trips %s", async (percentage) => {
    const { service } = setup("2.5");
    await service.setFeePercentage(percentage);
    await expect(service.getFeePercentage()).resolves.toBe(percentage);
  });

  it("propagates repository errors", async () => {
    const { service, repo } = setup();
    repo.save.mockRejectedValueOnce(new Error("db down"));
    await expect(service.setFeePercentage(1)).rejects.toThrow("db down");
  });
});
