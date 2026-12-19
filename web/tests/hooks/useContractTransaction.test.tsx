import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { renderHook, act } from "@testing-library/react";

const mockUseWallet = vi.fn();
const mockSignTransaction = vi.fn();
const mockGetAccount = vi.fn();
const mockSimulateTransaction = vi.fn();
const mockSendTransaction = vi.fn();
const mockGetTransaction = vi.fn();
const mockToast = vi.fn();
const mockBuild = vi.fn();
const mockFromXDR = vi.fn();
const mockAssembleBuild = vi.fn();

vi.mock("@/hooks/useWallet", () => ({
  useWallet: () => mockUseWallet(),
}));

vi.mock("@/lib/stellar/client", () => ({
  networkPassphraseConfig: "Test SDF Network ; September 2015",
  rpcClient: {
    getAccount: (...args: unknown[]) => mockGetAccount(...args),
    simulateTransaction: (...args: unknown[]) => mockSimulateTransaction(...args),
    sendTransaction: (...args: unknown[]) => mockSendTransaction(...args),
    getTransaction: (...args: unknown[]) => mockGetTransaction(...args),
  },
}));

vi.mock("@/lib/constants", () => ({
  CONTRACT_ID: "CTESTCONTRACT",
  stellarExplorerTx: (hash: string) => `https://stellar.expert/tx/${hash}`,
}));

vi.mock("@/lib/toast", () => ({
  toast: (...args: unknown[]) => mockToast(...args),
}));

vi.mock("@stellar/stellar-sdk", () => {
  class MockTransactionBuilder {
    static fromXDR(...args: unknown[]) {
      return mockFromXDR(...args);
    }
    addOperation() {
      return this;
    }
    setTimeout() {
      return this;
    }
    build() {
      return mockBuild();
    }
  }
  class MockContract {
    call() {
      return "mock-op";
    }
  }
  class MockAccount {
    constructor(
      public accountId: string,
      public sequence: string,
    ) {}
  }
  return {
    BASE_FEE: "100",
    TransactionBuilder: MockTransactionBuilder,
    Contract: MockContract,
    Account: MockAccount,
    Transaction: class {},
    xdr: {},
    rpc: {
      assembleTransaction: () => ({
        build: () => mockAssembleBuild(),
      }),
      Api: {
        isSimulationError: (res: { error?: string }) => Boolean(res?.error),
        GetTransactionStatus: {
          SUCCESS: "SUCCESS",
          FAILED: "FAILED",
          NOT_FOUND: "NOT_FOUND",
        },
      },
    },
  };
});

import {
  useContractTransaction,
  ContractTransactionError,
} from "@/hooks/useContractTransaction";

describe("useContractTransaction", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.useFakeTimers();

    mockUseWallet.mockReturnValue({
      address: "GABC123",
      signTransaction: mockSignTransaction,
    });
    mockGetAccount.mockResolvedValue({
      accountId: () => "GABC123",
      sequenceNumber: () => "1",
    });
    mockBuild.mockReturnValue({ toXDR: () => "built-xdr" });
    mockFromXDR.mockReturnValue({ toXDR: () => "parsed-xdr" });
    mockSimulateTransaction.mockResolvedValue({ result: "ok" });
    mockAssembleBuild.mockReturnValue({ toXDR: () => "prepared-xdr" });
    mockSignTransaction.mockResolvedValue("signed-xdr");
    mockSendTransaction.mockResolvedValue({
      status: "PENDING",
      hash: "tx-hash-123",
    });
    mockGetTransaction.mockResolvedValue({ status: "SUCCESS" });
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("rejects immediately when wallet is not connected", async () => {
    mockUseWallet.mockReturnValue({
      address: null,
      signTransaction: mockSignTransaction,
    });
    const onError = vi.fn();

    const { result } = renderHook(() => useContractTransaction());

    await act(async () => {
      await expect(
        result.current.execute({ method: "fund", args: [], onError }),
      ).rejects.toMatchObject({
        name: "ContractTransactionError",
        code: "WALLET_NOT_CONNECTED",
      });
    });

    expect(result.current.error).toBe("Wallet not connected");
    expect(onError).toHaveBeenCalledTimes(1);
    expect(mockSimulateTransaction).not.toHaveBeenCalled();
  });

  it("transitions through simulating, signing, submitting, confirming, and success", async () => {
    let resolveSim!: (v: unknown) => void;
    mockSimulateTransaction.mockImplementation(
      () => new Promise((r) => (resolveSim = r)),
    );

    let resolveSign!: (v: string) => void;
    mockSignTransaction.mockImplementation(
      () => new Promise((r) => (resolveSign = r)),
    );

    mockGetTransaction
      .mockResolvedValueOnce({ status: "NOT_FOUND" })
      .mockResolvedValueOnce({ status: "SUCCESS" });

    const onSuccess = vi.fn();
    const { result } = renderHook(() => useContractTransaction());

    expect(result.current.isSimulating).toBe(false);
    expect(result.current.isPending).toBe(false);
    expect(result.current.isSuccess).toBe(false);

    let executePromise!: Promise<string>;
    act(() => {
      executePromise = result.current.execute({
        method: "create_grant",
        args: [],
        onSuccess,
      });
    });

    // Simulating phase
    await act(async () => {
      await Promise.resolve();
    });
    expect(result.current.isSimulating).toBe(true);
    expect(result.current.isPending).toBe(false);

    // Complete simulation -> enters signing phase
    await act(async () => {
      resolveSim({ result: "ok" });
      await Promise.resolve();
    });
    expect(result.current.isSimulating).toBe(false);
    expect(mockSignTransaction).toHaveBeenCalledWith("prepared-xdr");

    // Complete signing -> enters submitting/confirming (isPending: true)
    await act(async () => {
      resolveSign("signed-xdr");
      await Promise.resolve();
    });
    expect(result.current.isPending).toBe(true);
    expect(result.current.txHash).toBe("tx-hash-123");

    // Advance poll interval for second getTransaction call -> SUCCESS
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });

    const hash = await executePromise;
    expect(hash).toBe("tx-hash-123");
    expect(result.current.isSuccess).toBe(true);
    expect(result.current.isPending).toBe(false);
    expect(result.current.error).toBeNull();
    expect(onSuccess).toHaveBeenCalledWith("tx-hash-123");
    expect(mockToast).toHaveBeenCalledWith(
      expect.objectContaining({
        title: "Transaction confirmed",
        variant: "success",
      }),
    );

    // Reset clears all state
    act(() => {
      result.current.reset();
    });
    expect(result.current.isSuccess).toBe(false);
    expect(result.current.isPending).toBe(false);
    expect(result.current.isSimulating).toBe(false);
    expect(result.current.txHash).toBeNull();
    expect(result.current.error).toBeNull();
  });

  it("handles user rejection during signing without error toast", async () => {
    mockSignTransaction.mockRejectedValueOnce(new Error("User declined"));
    const onError = vi.fn();

    const { result } = renderHook(() => useContractTransaction());

    await act(async () => {
      await expect(
        result.current.execute({ xdr: "raw-xdr", onError }),
      ).rejects.toMatchObject({
        code: "USER_REJECTED",
      });
    });

    expect(result.current.isPending).toBe(false);
    expect(result.current.isSimulating).toBe(false);
    expect(result.current.error).toBe("Transaction rejected by user");
    expect(onError).toHaveBeenCalledWith(expect.any(ContractTransactionError));
    expect(mockToast).toHaveBeenCalledWith(
      expect.objectContaining({
        title: "Transaction rejected",
        variant: "warning",
      }),
    );
  });

  it("handles simulation METHOD_NOT_FOUND and on-chain FAILED recovery via reset()", async () => {
    mockSimulateTransaction.mockResolvedValueOnce({
      error: "HostError: missing export foo",
    });

    const { result } = renderHook(() => useContractTransaction());

    await act(async () => {
      await expect(
        result.current.execute({ method: "foo", args: [] }),
      ).rejects.toMatchObject({
        code: "METHOD_NOT_FOUND",
      });
    });
    expect(result.current.error).toMatch(/Simulation failed/);

    // Now test on-chain failure
    mockSimulateTransaction.mockResolvedValueOnce({ result: "ok" });
    mockGetTransaction.mockResolvedValueOnce({ status: "FAILED" });

    await act(async () => {
      await expect(
        result.current.execute({ xdr: "raw-xdr" }),
      ).rejects.toThrow("Transaction failed on-chain");
    });

    expect(result.current.isPending).toBe(false);
    expect(result.current.error).toBe("Transaction failed on-chain");

    act(() => {
      result.current.reset();
    });
    expect(result.current.error).toBeNull();
    expect(result.current.txHash).toBeNull();
  });
});
