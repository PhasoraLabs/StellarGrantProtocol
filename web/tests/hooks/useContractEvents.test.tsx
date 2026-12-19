import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { renderHook, act } from "@testing-library/react";

vi.mock("@/lib/constants", () => ({
  API_URL: "http://localhost:4000",
}));

import { useContractEvents } from "@/hooks/useContractEvents";

type Listener = (event: MessageEvent) => void;

class MockEventSource {
  static instances: MockEventSource[] = [];
  url: string;
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  close = vi.fn();
  private listeners: Record<string, Listener[]> = {};

  constructor(url: string) {
    this.url = url;
    MockEventSource.instances.push(this);
  }

  addEventListener(type: string, cb: Listener) {
    this.listeners[type] = this.listeners[type] ?? [];
    this.listeners[type].push(cb);
  }

  emit(type: string, data: string) {
    for (const cb of this.listeners[type] ?? []) {
      cb({ data } as MessageEvent);
    }
  }
}

describe("useContractEvents", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    MockEventSource.instances = [];
    vi.stubGlobal("EventSource", MockEventSource);
    vi.stubGlobal(
      "fetch",
      vi.fn(async () =>
        new Response(
          JSON.stringify({ grant: { funded: "100" }, milestones: [] }),
          { status: 200 },
        ),
      ),
    );
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("does not connect or poll when grantId is omitted", () => {
    const { result } = renderHook(() => useContractEvents());

    expect(MockEventSource.instances).toHaveLength(0);
    expect(fetch).not.toHaveBeenCalled();
    expect(result.current.connectionStatus).toBe("disconnected");
    expect(result.current.isConnected).toBe(false);
    expect(result.current.events).toEqual([]);
    expect(result.current.latestEvent).toBeNull();
  });

  it("subscribes to SSE events, updates state, and clears events", async () => {
    const { result } = renderHook(() =>
      useContractEvents({ grantId: "grant-42" }),
    );

    await act(async () => {
      await Promise.resolve();
    });

    expect(MockEventSource.instances).toHaveLength(1);
    const source = MockEventSource.instances[0];
    expect(source.url).toBe("/api/events?grantId=grant-42");

    act(() => {
      source.onopen?.();
    });

    expect(result.current.connectionStatus).toBe("connected");
    expect(result.current.isConnected).toBe(true);
    expect(result.current.error).toBeNull();

    act(() => {
      source.emit(
        "contract_event",
        JSON.stringify({
          type: "GrantFunded",
          data: { grant_id: "grant-42", amount: "500" },
          ledger: 123,
          timestamp: new Date().toISOString(),
        }),
      );
    });

    expect(result.current.events).toHaveLength(1);
    expect(result.current.latestEvent?.type).toBe("GrantFunded");

    // Malformed payload sets error status
    act(() => {
      source.emit("contract_event", "{bad-json");
    });
    expect(result.current.connectionStatus).toBe("error");

    // clearEvents resets events and latestEvent
    act(() => {
      result.current.clearEvents();
    });
    expect(result.current.events).toEqual([]);
    expect(result.current.latestEvent).toBeNull();
  });

  it("falls back to polling on EventSource error, deduplicates unchanged snapshots, and emits on state changes", async () => {
    const fetchMock = vi.fn();
    fetchMock
      // Initial poll on mount
      .mockResolvedValueOnce(
        new Response(
          JSON.stringify({
            grant: { funded: "100" },
            milestones: [{ status: "open" }],
          }),
          { status: 200 },
        ),
      )
      // Poll triggered immediately on SSE error — identical snapshot (deduplicated)
      .mockResolvedValueOnce(
        new Response(
          JSON.stringify({
            grant: { funded: "100" },
            milestones: [{ status: "open" }],
          }),
          { status: 200 },
        ),
      )
      // 10s interval poll — funded increased -> GrantFunded
      .mockResolvedValueOnce(
        new Response(
          JSON.stringify({
            grant: { funded: "250" },
            milestones: [{ status: "open" }],
          }),
          { status: 200 },
        ),
      )
      // 20s interval poll — milestone approved -> MilestoneApproved
      .mockResolvedValueOnce(
        new Response(
          JSON.stringify({
            grant: { funded: "250" },
            milestones: [{ status: "approved" }],
          }),
          { status: 200 },
        ),
      );
    vi.stubGlobal("fetch", fetchMock);

    const { result } = renderHook(() =>
      useContractEvents({ grantId: "grant-1" }),
    );

    await act(async () => {
      await Promise.resolve();
    });

    // Baseline poll should not emit an event
    expect(result.current.events).toHaveLength(0);

    const source = MockEventSource.instances[0];
    await act(async () => {
      source.onerror?.();
      await Promise.resolve();
    });

    expect(source.close).toHaveBeenCalledTimes(1);
    // Identical snapshot -> still 0 events
    expect(result.current.events).toHaveLength(0);

    // Advance 10s -> funded increased
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10_000);
    });
    expect(result.current.events).toHaveLength(1);
    expect(result.current.latestEvent?.type).toBe("GrantFunded");
    expect(result.current.latestEvent?.data).toMatchObject({
      grant_id: "grant-1",
      amount: "150",
    });

    // Advance another 10s -> milestone approved
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10_000);
    });
    expect(result.current.events).toHaveLength(2);
    expect(result.current.latestEvent?.type).toBe("MilestoneApproved");
  });

  it("polls when EventSource is undefined and cleans up interval and EventSource on unmount", async () => {
    vi.stubGlobal("EventSource", undefined);

    const { unmount } = renderHook(() =>
      useContractEvents({ grantId: "grant-99" }),
    );

    await act(async () => {
      await Promise.resolve();
    });

    const initialCalls = vi.mocked(fetch).mock.calls.length;
    expect(initialCalls).toBeGreaterThanOrEqual(1);

    await act(async () => {
      await vi.advanceTimersByTimeAsync(10_000);
    });
    const callsBeforeUnmount = vi.mocked(fetch).mock.calls.length;
    expect(callsBeforeUnmount).toBeGreaterThan(initialCalls);

    unmount();

    await act(async () => {
      await vi.advanceTimersByTimeAsync(30_000);
    });
    expect(vi.mocked(fetch).mock.calls.length).toBe(callsBeforeUnmount);
  });

  it("closes EventSource on unmount", async () => {
    const { unmount } = renderHook(() =>
      useContractEvents({ grantId: "grant-close" }),
    );

    await act(async () => {
      await Promise.resolve();
    });

    const source = MockEventSource.instances[0];
    unmount();
    expect(source.close).toHaveBeenCalledTimes(1);
  });
});
