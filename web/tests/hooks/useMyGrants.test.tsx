import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useMyGrants } from "@/hooks/useMyGrants";
import { useWalletStore } from "@/lib/store";

function renderUseMyGrants() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  return renderHook(() => useMyGrants(), { wrapper });
}

describe("useMyGrants", () => {
  beforeEach(() => {
    useWalletStore.setState({ address: null });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("does not fetch grants when no wallet is connected", () => {
    const fetchMock = vi.fn();
    vi.stubGlobal("fetch", fetchMock);

    const { result } = renderUseMyGrants();

    expect(result.current.data).toBeNull();
    expect(result.current.isLoading).toBe(false);
    expect(result.current.isEmpty).toBe(true);
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it("fetches grants for the connected wallet and keeps owned and funded results separate", async () => {
    const address = "GOWNER";
    useWalletStore.setState({ address });
    const owned = [{ id: "owned-1" }];
    const funded = [{ id: "funded-1" }];
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      const grants = url.includes("?owner=") ? owned : funded;
      return new Response(JSON.stringify({ grants }), { status: 200 });
    });
    vi.stubGlobal("fetch", fetchMock);

    const { result } = renderUseMyGrants();

    await waitFor(() => expect(result.current.data?.funded).toEqual(funded));

    expect(result.current.data?.owned).toEqual(owned);
    expect(result.current.isEmpty).toBe(false);
    expect(fetchMock).toHaveBeenCalledTimes(2);
    expect(fetchMock).toHaveBeenCalledWith(`/api/grants?owner=${address}`);
    expect(fetchMock).toHaveBeenCalledWith(`/api/grants?funder=${address}`);
  });
});
