import { describe, it, expect, vi, beforeEach } from "vitest";
import { act, renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { GrantBalances } from "@/lib/stellar/balances";
import { useGrantBalances } from "@/hooks/useGrantBalances";

const { mockGetGrantBalances } = vi.hoisted(() => ({
  mockGetGrantBalances: vi.fn(),
}));

vi.mock("@/lib/stellar/balances", () => ({
  getGrantBalances: (contractAddress: string) =>
    mockGetGrantBalances(contractAddress),
}));

function makeSnapshot(balances: GrantBalances["balances"]): GrantBalances {
  return {
    contractAddress: "CGRANT",
    balances,
    ledger: 42,
    fetchedAt: new Date("2026-01-01T00:00:00.000Z"),
  };
}

function renderUseGrantBalances() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  return renderHook(
    () => useGrantBalances({ contractAddress: "CGRANT", pollInterval: 60_000 }),
    { wrapper },
  );
}

describe("useGrantBalances", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("loads all token balances and selects the native XLM balance", async () => {
    const snapshot = makeSnapshot([
      {
        assetCode: "XLM",
        assetIssuer: "",
        isNative: true,
        rawBalance: "12.5000000",
        balanceStroops: 125_000_000n,
        formatted: "12.5000000",
      },
      {
        assetCode: "USDC",
        assetIssuer: "GISSUER",
        isNative: false,
        rawBalance: "3.2500000",
        balanceStroops: 32_500_000n,
        formatted: "3.2500000",
      },
    ]);
    mockGetGrantBalances.mockResolvedValue(snapshot);

    const { result } = renderUseGrantBalances();

    await waitFor(() => expect(result.current.balances).toEqual(snapshot));

    expect(result.current.isLoading).toBe(false);
    expect(result.current.balanceList).toHaveLength(2);
    expect(result.current.balanceList[1].formatted).toBe("3.2500000");
    expect(result.current.xlmBalance).toEqual(snapshot.balances[0]);
    expect(result.current.lastUpdated).toEqual(snapshot.fetchedAt);
    expect(mockGetGrantBalances).toHaveBeenCalledWith("CGRANT");
  });

  it("fetches updated balances when refetch is called", async () => {
    const initial = makeSnapshot([]);
    const updated = makeSnapshot([
      {
        assetCode: "XLM",
        assetIssuer: "",
        isNative: true,
        rawBalance: "1.0000000",
        balanceStroops: 10_000_000n,
        formatted: "1.0000000",
      },
    ]);
    mockGetGrantBalances
      .mockResolvedValueOnce(initial)
      .mockResolvedValueOnce(updated);

    const { result } = renderUseGrantBalances();
    await waitFor(() => expect(result.current.balances).toEqual(initial));

    await act(async () => {
      await result.current.refetch();
    });

    await waitFor(() => expect(result.current.balances).toEqual(updated));
    expect(mockGetGrantBalances).toHaveBeenCalledTimes(2);
  });

  it("exposes a balance fetch error", async () => {
    const error = new Error("Horizon unavailable");
    mockGetGrantBalances.mockRejectedValue(error);

    const { result } = renderUseGrantBalances();

    await waitFor(() => expect(result.current.error).toBe(error));
    expect(result.current.balances).toBeNull();
  });
});
