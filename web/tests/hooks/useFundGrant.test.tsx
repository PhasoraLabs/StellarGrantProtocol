import { describe, it, expect, vi, beforeEach } from "vitest";
import { renderHook, act, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const mockUseWalletStore = vi.fn();
const mockLoadAccount = vi.fn();
const mockToast = vi.fn();

vi.mock("@/lib/store/walletStore", () => ({
  useWalletStore: () => mockUseWalletStore(),
}));

vi.mock("@/lib/stellar/client", () => ({
  getHorizonClient: () => ({
    loadAccount: mockLoadAccount,
  }),
}));

vi.mock("@/lib/toast", () => ({
  toast: (...args: unknown[]) => mockToast(...args),
}));

import { useFundGrant, validateFundAmount } from "@/hooks/useFundGrant";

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

describe("useFundGrant", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockUseWalletStore.mockReturnValue({ address: "GABC1234567890" });
    mockLoadAccount.mockResolvedValue({
      balances: [
        { asset_type: "native", balance: "100.0000000" },
        { asset_type: "credit_alphanum4", asset_code: "USDC", balance: "50.5" },
      ],
    });
  });

  it("loads wallet XLM and token balances when connected", async () => {
    const { result } = renderHook(() => useFundGrant(), {
      wrapper: createWrapper(),
    });

    await waitFor(() => {
      expect(result.current.isBalanceLoading).toBe(false);
      expect(result.current.walletBalance).not.toBeNull();
    });

    expect(result.current.walletBalance).toEqual({
      xlm: 1_000_000_000n,
      tokens: { USDC: 505_000_000n },
    });
  });

  it("sets walletBalance to null when Horizon fails to load account", async () => {
    mockLoadAccount.mockRejectedValueOnce(new Error("Horizon unavailable"));

    const { result } = renderHook(() => useFundGrant(), {
      wrapper: createWrapper(),
    });

    await waitFor(() => {
      expect(result.current.isBalanceLoading).toBe(false);
    });

    expect(result.current.walletBalance).toBeNull();
  });

  it("guards against disconnected wallet and sets error state", async () => {
    mockUseWalletStore.mockReturnValue({ address: null });

    const { result } = renderHook(() => useFundGrant(), {
      wrapper: createWrapper(),
    });

    expect(result.current.walletBalance).toBeNull();

    await act(async () => {
      await expect(
        result.current.fund({
          grantId: "grant-1",
          amount: 10_000_000n,
          token: "native",
        }),
      ).rejects.toThrow("Wallet not connected");
    });

    expect(result.current.txStatus).toBe("error");
    expect(result.current.error).toBe("Wallet not connected");
    expect(mockToast).toHaveBeenCalledWith(
      expect.objectContaining({
        title: "Connection Required",
        description: "Wallet not connected",
        variant: "error",
      }),
    );
  });

  it("rejects zero and negative amounts before submitting", async () => {
    const { result } = renderHook(() => useFundGrant(), {
      wrapper: createWrapper(),
    });

    await waitFor(() => expect(result.current.walletBalance).not.toBeNull());

    await act(async () => {
      await expect(
        result.current.fund({ grantId: "grant-1", amount: 0n, token: "native" }),
      ).rejects.toThrow("Amount must be greater than zero");
    });

    expect(result.current.txStatus).toBe("error");
    expect(result.current.error).toBe("Amount must be greater than zero");
    expect(mockToast).toHaveBeenCalledWith(
      expect.objectContaining({
        title: "Invalid amount",
        description: "Amount must be greater than zero",
        variant: "error",
      }),
    );

    await act(async () => {
      await expect(
        result.current.fund({ grantId: "grant-1", amount: -5n, token: "native" }),
      ).rejects.toThrow("Amount must be greater than zero");
    });
  });

  it("rejects amounts exceeding available native or token balance", async () => {
    const { result } = renderHook(() => useFundGrant(), {
      wrapper: createWrapper(),
    });

    await waitFor(() => expect(result.current.walletBalance).not.toBeNull());

    await act(async () => {
      await expect(
        result.current.fund({
          grantId: "grant-1",
          amount: 2_000_000_000n,
          token: "native",
        }),
      ).rejects.toThrow("Amount exceeds your wallet balance");
    });

    expect(result.current.txStatus).toBe("error");
    expect(result.current.error).toBe("Amount exceeds your wallet balance");

    await act(async () => {
      await expect(
        result.current.fund({
          grantId: "grant-1",
          amount: 600_000_000n,
          token: "USDC",
        }),
      ).rejects.toThrow("Amount exceeds your wallet balance");
    });
  });

  it("handles funding failure and resets state via reset()", async () => {
    const { result } = renderHook(() => useFundGrant(), {
      wrapper: createWrapper(),
    });

    await waitFor(() => expect(result.current.walletBalance).not.toBeNull());

    await act(async () => {
      await expect(
        result.current.fund({
          grantId: "grant-1",
          amount: 100_000_000n,
          token: "native",
        }),
      ).rejects.toThrow(/Real Soroban integration required/);
    });

    expect(result.current.txStatus).toBe("error");
    expect(result.current.error).toMatch(/Real Soroban integration required/);
    expect(mockToast).toHaveBeenCalledWith(
      expect.objectContaining({
        title: "Funding failed",
        variant: "error",
      }),
    );

    act(() => {
      result.current.reset();
    });

    expect(result.current.txStatus).toBe("idle");
    expect(result.current.error).toBeNull();
    expect(result.current.txHash).toBeNull();
    expect(result.current.explorerUrl).toBeNull();
  });

  it("validateFundAmount handles missing token keys as 0n balance", () => {
    expect(
      validateFundAmount(1n, "EURC", { xlm: 100n, tokens: { USDC: 50n } }),
    ).toBe("Amount exceeds your wallet balance");
  });
});
