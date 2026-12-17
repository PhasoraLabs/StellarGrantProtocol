import { afterEach, describe, expect, it, vi } from "vitest";
import { act, renderHook, waitFor } from "@testing-library/react";
import { useNetworkStatus } from "@/hooks/useNetworkStatus";

const { mockGetNetworkDetails } = vi.hoisted(() => ({
  mockGetNetworkDetails: vi.fn(),
}));

vi.mock("@stellar/freighter-api", () => ({
  getNetworkDetails: mockGetNetworkDetails,
}));

afterEach(() => {
  vi.unstubAllGlobals();
  Reflect.deleteProperty(window, "stellar");
});

describe("useNetworkStatus", () => {
  it("tracks browser offline and online events", () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue(new Response(null, { status: 200 })),
    );
    const { result, unmount } = renderHook(() => useNetworkStatus());
    const previousLastOnline = result.current.lastOnline;

    act(() => {
      window.dispatchEvent(new Event("offline"));
    });
    expect(result.current.isOnline).toBe(false);

    act(() => {
      window.dispatchEvent(new Event("online"));
    });
    expect(result.current.isOnline).toBe(true);
    expect(result.current.lastOnline).toBeInstanceOf(Date);
    expect(result.current.lastOnline?.getTime()).toBeGreaterThanOrEqual(
      previousLastOnline?.getTime() ?? 0,
    );
    unmount();
  });

  it("detects when the wallet is connected to another Stellar network", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue(new Response(null, { status: 200 })),
    );
    Object.defineProperty(window, "stellar", {
      configurable: true,
      value: { freighter: {} },
    });
    const appNetwork = process.env.NEXT_PUBLIC_STELLAR_NETWORK ?? "testnet";
    const otherNetwork = appNetwork === "testnet" ? "mainnet" : "testnet";
    mockGetNetworkDetails.mockResolvedValue({ network: otherNetwork });

    const { result } = renderHook(() => useNetworkStatus());

    await waitFor(() => expect(result.current.walletNetwork).toBe(otherNetwork));
    expect(result.current.isNetworkMismatch).toBe(true);
  });
});
