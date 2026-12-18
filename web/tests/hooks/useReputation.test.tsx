import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, renderHook, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const { mockContributorScore, mockApiGet } = vi.hoisted(() => ({
  mockContributorScore: vi.fn(),
  mockApiGet: vi.fn(),
}));

vi.mock("@/lib/stellar/contract", () => ({
  contractClient: { contributorScore: mockContributorScore },
}));

vi.mock("@/lib/api", () => ({
  api: { get: mockApiGet },
}));

import { useReputation } from "@/hooks/useReputation";
import { WalletInfo } from "@/components/wallet/WalletInfo";

function createWrapper() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return function Wrapper({ children }: { children: ReactNode }) {
    return (
      <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
    );
  };
}

function ReputationTierProbe() {
  const { score } = useReputation("GCONTRIBUTOR");
  return (
    <WalletInfo
      address="GCONTRIBUTOR"
      network="testnet"
      balance={null}
      reputation={score}
    />
  );
}

describe("useReputation", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("reports loading while fetching and prefers API score data", async () => {
    let resolveContract!: (score: number) => void;
    let resolveApi!: (response: {
      data: { reputation: number; grants_participated: number; total_earned: string };
    }) => void;

    mockContributorScore.mockReturnValue(
      new Promise<number>((resolve) => {
        resolveContract = resolve;
      }),
    );
    mockApiGet.mockReturnValue(
      new Promise((resolve) => {
        resolveApi = resolve;
      }),
    );

    const { result } = renderHook(() => useReputation("GCONTRIBUTOR"), {
      wrapper: createWrapper(),
    });

    expect(result.current.isLoading).toBe(true);
    expect(result.current.score).toBeNull();
    expect(result.current.grantsCompleted).toBe(0);
    expect(result.current.totalEarned).toBe(0n);

    resolveContract(45);
    resolveApi({
      data: {
        reputation: 82,
        grants_participated: 3,
        total_earned: "10000000",
      },
    });

    await waitFor(() => expect(result.current.isLoading).toBe(false));
    expect(result.current.score).toBe(82);
    expect(result.current.grantsCompleted).toBe(3);
    expect(result.current.totalEarned).toBe(10000000n);
    expect(result.current.scoreInfo.score).toBe(82);
    expect(result.current.scoreInfo.tooltipContent).toContain("Reputation Score: 82");
  });

  it("falls back to the contract score when the API request fails", async () => {
    mockContributorScore.mockResolvedValue(54);
    mockApiGet.mockRejectedValue(new Error("API unavailable"));

    const { result } = renderHook(() => useReputation("GCONTRIBUTOR"), {
      wrapper: createWrapper(),
    });

    await waitFor(() => expect(result.current.isLoading).toBe(false));
    expect(result.current.score).toBe(54);
    expect(result.current.grantsCompleted).toBe(0);
    expect(result.current.totalEarned).toBe(0n);
    expect(result.current.error).toBeNull();
  });

  it("uses safe defaults and exposes an error when both sources fail", async () => {
    mockContributorScore.mockRejectedValue(new Error("Contract unavailable"));
    mockApiGet.mockRejectedValue(new Error("API unavailable"));

    const { result } = renderHook(() => useReputation("GCONTRIBUTOR"), {
      wrapper: createWrapper(),
    });

    await waitFor(() => expect(result.current.isLoading).toBe(false));
    expect(result.current.score).toBeNull();
    expect(result.current.grantsCompleted).toBe(0);
    expect(result.current.totalEarned).toBe(0n);
    expect(result.current.error?.message).toBe(
      "Failed to fetch reputation from all sources",
    );
    expect(result.current.scoreInfo.tooltipContent).toContain(
      "Reputation score not yet calculated",
    );
  });

  it.each([
    [75, "Excellent"],
    [40, "Moderate"],
    [39, "Low"],
  ])("maps reputation score %i to the %s tier", async (score, expectedTier) => {
    mockContributorScore.mockResolvedValue(score);
    mockApiGet.mockResolvedValue({ data: { reputation: score } });
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });

    render(
      <QueryClientProvider client={queryClient}>
        <ReputationTierProbe />
      </QueryClientProvider>,
    );

    expect(await screen.findByText(expectedTier)).toBeInTheDocument();
  });
});
