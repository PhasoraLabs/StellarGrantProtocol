import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { MilestoneVote } from "@/types";

const { mockVoteOnMilestone, mockExecute, mockUseMilestone, mockWalletState } =
  vi.hoisted(() => ({
    mockVoteOnMilestone: vi.fn(),
    mockExecute: vi.fn(),
    mockUseMilestone: vi.fn(),
    mockWalletState: {
      address: "GCONTRIBUTOR",
      network: "testnet",
    },
  }));

vi.mock("@/lib/store/walletStore", () => ({
  useWalletStore: () => mockWalletState,
}));

vi.mock("@/hooks/useMilestone", () => ({
  useMilestone: mockUseMilestone,
}));

vi.mock("@/lib/stellar/contract", () => ({
  contractClient: { voteOnMilestone: mockVoteOnMilestone },
}));

vi.mock("@/hooks/useContractTransaction", () => ({
  useContractTransaction: () => ({ execute: mockExecute }),
}));

import { useVoting } from "@/hooks/useVoting";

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

describe("useVoting", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockWalletState.address = "GCONTRIBUTOR";
    mockWalletState.network = "testnet";
    mockUseMilestone.mockReturnValue({ votes: [] });
    mockVoteOnMilestone.mockResolvedValue("vote-xdr");
    mockExecute.mockResolvedValue("transaction-hash");
  });

  it.each([
    { approve: true, expectedVote: "approve" },
    { approve: false, expectedVote: "reject" },
  ] as const)(
    "submits an $expectedVote vote after confirmation",
    async ({ approve, expectedVote }) => {
      const onToast = vi.fn();
      window.addEventListener("stellar:toast", onToast);
      const { result } = renderHook(
        () => useVoting({ grantId: "grant-42", milestoneIdx: 2 }),
        { wrapper: createWrapper() },
      );

      await act(async () => {
        await result.current.vote(approve);
      });
      expect(result.current.confirmationDialog.isOpen).toBe(true);
      expect(result.current.confirmationDialog.voteToConfirm).toBe(approve);

      await act(async () => {
        await result.current.confirmationDialog.submitConfirmedVote();
      });

      expect(mockVoteOnMilestone).toHaveBeenCalledWith(
        "grant-42",
        2,
        approve,
        "GCONTRIBUTOR",
      );
      expect(mockExecute).toHaveBeenCalledWith({ xdr: "vote-xdr" });
      expect(result.current.hasVoted).toBe(true);
      expect(result.current.votes[0]?.vote).toBe(expectedVote);
      expect(result.current.isSubmitting).toBe(false);
      expect(onToast).toHaveBeenCalled();
      window.removeEventListener("stellar:toast", onToast);
    },
  );

  it("keeps the submitting flag set until the contract call finishes", async () => {
    let resolveVote!: (xdr: string) => void;
    mockVoteOnMilestone.mockReturnValue(
      new Promise<string>((resolve) => {
        resolveVote = resolve;
      }),
    );
    const { result } = renderHook(
      () => useVoting({ grantId: "grant-42", milestoneIdx: 2 }),
      { wrapper: createWrapper() },
    );

    await act(async () => {
      await result.current.vote(true);
    });

    let submission!: Promise<void>;
    act(() => {
      submission = result.current.confirmationDialog.submitConfirmedVote();
    });
    expect(result.current.isSubmitting).toBe(true);

    await act(async () => {
      resolveVote("vote-xdr");
      await submission;
    });
    expect(result.current.isSubmitting).toBe(false);
  });

  it("blocks a second vote from a wallet already in the milestone vote list", async () => {
    mockUseMilestone.mockReturnValue({
      votes: [
        {
          reviewer: "GCONTRIBUTOR",
          vote: "approve",
          voted_at: 1n,
        } satisfies MilestoneVote,
      ],
    });
    const { result } = renderHook(
      () => useVoting({ grantId: "grant-42", milestoneIdx: 2 }),
      { wrapper: createWrapper() },
    );

    await waitFor(() => expect(result.current.hasVoted).toBe(true));
    await act(async () => {
      await result.current.vote(false);
    });

    expect(result.current.error).toBe("You have already voted on this milestone.");
    expect(result.current.confirmationDialog.isOpen).toBe(false);
    expect(mockVoteOnMilestone).not.toHaveBeenCalled();
  });

  it.each([
    { rejection: new Error("Ledger rejected transaction"), expected: "Ledger rejected transaction" },
    { rejection: "unknown failure", expected: "Transaction failed. Please try again." },
  ])("maps transaction failures to a user-facing error", async ({ rejection, expected }) => {
    mockVoteOnMilestone.mockRejectedValueOnce(rejection);
    const onToast = vi.fn();
    window.addEventListener("stellar:toast", onToast);
    const { result } = renderHook(
      () => useVoting({ grantId: "grant-42", milestoneIdx: 2 }),
      { wrapper: createWrapper() },
    );

    await act(async () => {
      await result.current.vote(true);
    });
    await act(async () => {
      await result.current.confirmationDialog.submitConfirmedVote();
    });

    expect(result.current.error).toBe(expected);
    expect(result.current.votes).toEqual([]);
    expect(result.current.isSubmitting).toBe(false);
    expect(onToast).toHaveBeenCalled();
    window.removeEventListener("stellar:toast", onToast);
  });
});
