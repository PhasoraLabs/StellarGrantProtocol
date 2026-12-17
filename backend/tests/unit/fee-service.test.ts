import { describe, expect, it, vi } from "vitest";
import { FeeService } from "../../src/services/fee-service";

function setup(percentage?: string, fees: { feeAmount: string }[] = []) {
  const feeRepo = { save: vi.fn(async (row: unknown) => row), find: vi.fn(async () => fees) };
  const configRepo = {
    findOne: vi.fn(async () =>
      percentage === undefined ? null : { key: "platform_fee_percentage", value: percentage },
    ),
  };
  return { feeRepo, configRepo, service: new FeeService(feeRepo as any, configRepo as any) };
}

const feeFor = (percentage: string | undefined, amount: string) =>
  setup(percentage).service.calculateAndRecordFee(1, "GFUNDER", amount);

describe("FeeService.calculateAndRecordFee (#1577)", () => {
  it("returns and records the fee using the configured percentage", async () => {
    const { service, feeRepo, configRepo } = setup("2.5");
    await expect(service.calculateAndRecordFee(7, "GFUNDER", "10000")).resolves.toBe("250");
    expect(configRepo.findOne).toHaveBeenCalledWith({ where: { key: "platform_fee_percentage" } });
    expect(feeRepo.save).toHaveBeenCalledTimes(1);
    expect(feeRepo.save).toHaveBeenCalledWith({
      grantId: 7,
      funderAddress: "GFUNDER",
      totalContribution: "10000",
      feeAmount: "250",
      feePercentage: "2.5",
    });
  });

  it("charges nothing on a zero amount", async () => {
    await expect(feeFor("2.5", "0")).resolves.toBe("0");
  });

  it("charges nothing when no fee is configured", async () => {
    await expect(feeFor(undefined, "10000")).resolves.toBe("0");
  });

  it.each([
    ["1", "0"],
    ["39", "0"], // 0.975 stroops
    ["40", "1"], // exactly 1 stroop
    ["79", "1"], // 1.975 stroops
    ["80", "2"],
  ])("rounds fractional stroops down: 2.5%% of %s is %s", async (amount, fee) => {
    await expect(feeFor("2.5", amount)).resolves.toBe(fee);
  });

  it.each([
    ["0", "0"],
    ["0.01", "1"],
    ["99.99", "9999"],
    ["100", "10000"],
  ])("handles the boundary percentage %s", async (percentage, fee) => {
    await expect(feeFor(percentage, "10000")).resolves.toBe(fee);
  });

  it.each([
    ["0.29", "29"],
    ["0.57", "57"],
    ["1.15", "115"],
  ])("does not lose a basis point to float error at %s%%", async (percentage, fee) => {
    await expect(feeFor(percentage, "10000")).resolves.toBe(fee);
  });

  it("truncates percentages finer than one basis point", async () => {
    await expect(feeFor("2.559", "10000")).resolves.toBe("255");
    await expect(feeFor("0.009", "10000")).resolves.toBe("0");
  });

  it("stays exact above Number.MAX_SAFE_INTEGER", async () => {
    await expect(feeFor("100", "9007199254740993")).resolves.toBe("9007199254740993");
  });
});

describe("FeeService.getTotalFeesCollected (#1577)", () => {
  it("returns 0 when no fees were recorded", async () => {
    await expect(setup().service.getTotalFeesCollected()).resolves.toBe("0");
  });

  it("sums fees without losing precision", async () => {
    const { service } = setup(undefined, [{ feeAmount: "9007199254740993" }, { feeAmount: "2" }]);
    await expect(service.getTotalFeesCollected()).resolves.toBe("9007199254740995");
  });
});
