import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { RateLimitAlertService } from "../../src/services/rate-limit-alert-service";

const { warn, broadcast } = vi.hoisted(() => ({
  warn: vi.fn(),
  broadcast: vi.fn(),
}));

vi.mock("../../src/config/env", () => ({
  env: {
    rateLimitAlertWindowMinutes: 5,
    rateLimitAlertThreshold: 10,
    rateLimitAlertCooldownMinutes: 15,
  },
}));
vi.mock("../../src/config/logger", () => ({ logger: { warn } }));
vi.mock("../../src/services/notification-service", () => ({ notificationService: { broadcast } }));

function setup(hits: string | undefined = "0") {
  const getRawOne = vi.fn(async () => (hits === undefined ? undefined : { hits }));
  const qb: any = {
    select: vi.fn(() => qb),
    where: vi.fn(() => qb),
    getRawOne,
  };
  const repo = { createQueryBuilder: vi.fn(() => qb) };
  const dataSource = { getRepository: vi.fn(() => repo) };
  return {
    service: new RateLimitAlertService(dataSource as any),
    qb,
    repo,
    getRawOne,
  };
}

describe("RateLimitAlertService (#1580)", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-12-17T12:00:00Z"));
    warn.mockReset();
    broadcast.mockReset();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("alerts when the threshold is crossed and includes the window payload", async () => {
    const { service, qb, repo } = setup("12");

    await service.checkOnce();

    expect(repo.createQueryBuilder).toHaveBeenCalledWith("rl");
    expect(qb.select).toHaveBeenCalledWith("COUNT(*)", "hits");
    expect(qb.where).toHaveBeenCalledWith("rl.createdAt >= :since", {
      since: new Date("2026-12-17T11:55:00Z"),
    });
    expect(warn).toHaveBeenCalledWith("Rate limit spike detected", {
      type: "rate_limit_spike",
      windowMinutes: 5,
      hits: 12,
      threshold: 10,
      since: "2026-12-17T11:55:00.000Z",
    });
    expect(broadcast).toHaveBeenCalledWith("rate_limit_spike", {
      type: "rate_limit_spike",
      windowMinutes: 5,
      hits: 12,
      threshold: 10,
      since: "2026-12-17T11:55:00.000Z",
    });
  });

  it("alerts at exactly the configured threshold", async () => {
    const { service } = setup("10");

    await service.checkOnce();

    expect(warn).toHaveBeenCalledOnce();
    expect(broadcast).toHaveBeenCalledOnce();
  });

  it.each(["2", "0", undefined])("stays quiet for %s hits below the threshold", async (hits) => {
    const { service, getRawOne } = setup(hits);

    await service.checkOnce();

    expect(getRawOne).toHaveBeenCalledOnce();
    expect(warn).not.toHaveBeenCalled();
    expect(broadcast).not.toHaveBeenCalled();
  });

  it("suppresses duplicate alerts during cooldown and alerts again afterwards", async () => {
    const { service, repo } = setup("25");

    await service.checkOnce();
    await service.checkOnce();

    expect(repo.createQueryBuilder).toHaveBeenCalledTimes(1);
    expect(warn).toHaveBeenCalledTimes(1);
    expect(broadcast).toHaveBeenCalledTimes(1);

    vi.setSystemTime(new Date("2026-12-17T12:16:00Z"));
    await service.checkOnce();

    expect(repo.createQueryBuilder).toHaveBeenCalledTimes(2);
    expect(warn).toHaveBeenCalledTimes(2);
    expect(broadcast).toHaveBeenCalledTimes(2);
  });
});
