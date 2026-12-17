import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, renderHook, waitFor } from "@testing-library/react";
import { useNotifications } from "@/hooks/useNotifications";
import { useWalletStore } from "@/lib/store/walletStore";

const { mockUseSocket } = vi.hoisted(() => ({
  mockUseSocket: vi.fn(),
}));

vi.mock("@/hooks/useSocket", () => ({
  useSocket: () => mockUseSocket(),
}));

const STORAGE_KEY = "sg-notifications";
const WALLET_ADDRESS = "GNOTIFICATIONWALLET";

function storedNotification(id: string, read: boolean) {
  return {
    id,
    type: "grant_funded",
    title: `Notification ${id}`,
    description: `Description ${id}`,
    timestamp: "2026-01-01T00:00:00.000Z",
    read,
  };
}

describe("useNotifications", () => {
  beforeEach(() => {
    localStorage.clear();
    useWalletStore.setState({ address: WALLET_ADDRESS });
    mockUseSocket.mockReturnValue({ lastNotification: null });
  });

  it("hydrates notifications and derives the unread count", () => {
    localStorage.setItem(
      STORAGE_KEY,
      JSON.stringify([
        storedNotification("unread-1", false),
        storedNotification("read-1", true),
        storedNotification("unread-2", false),
      ]),
    );

    const { result } = renderHook(() => useNotifications());

    expect(result.current.notifications.map(({ id }) => id)).toEqual([
      "unread-1",
      "read-1",
      "unread-2",
    ]);
    expect(result.current.notifications[0].timestamp).toBeInstanceOf(Date);
    expect(result.current.unreadCount).toBe(2);
  });

  it("marks one notification as read optimistically and persists the change", () => {
    localStorage.setItem(
      STORAGE_KEY,
      JSON.stringify([
        storedNotification("first", false),
        storedNotification("second", false),
      ]),
    );
    const { result } = renderHook(() => useNotifications());

    act(() => result.current.markAsRead("first"));

    expect(result.current.notifications[0].read).toBe(true);
    expect(result.current.notifications[1].read).toBe(false);
    expect(result.current.unreadCount).toBe(1);
    expect(JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "[]")[0].read).toBe(true);
  });

  it("marks all notifications as read", () => {
    localStorage.setItem(
      STORAGE_KEY,
      JSON.stringify([
        storedNotification("first", false),
        storedNotification("second", false),
      ]),
    );
    const { result } = renderHook(() => useNotifications());

    act(() => result.current.markAllAsRead());

    expect(result.current.notifications.every(({ read }) => read)).toBe(true);
    expect(result.current.unreadCount).toBe(0);
    expect(
      JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "[]").every(
        (notification: { read: boolean }) => notification.read,
      ),
    ).toBe(true);
  });

  it("adds a socket notification only when relevant to the connected wallet", async () => {
    mockUseSocket.mockReturnValue({
      lastNotification: {
        type: "grant_funded",
        payload: { grantId: "42", funder: WALLET_ADDRESS },
        timestamp: "2026-03-01T12:00:00.000Z",
      },
    });

    const { result, rerender } = renderHook(() => useNotifications());

    await waitFor(() =>
      expect(result.current.notifications[0]?.title).toBe("Grant Funded"),
    );
    expect(result.current.notifications[0].grantId).toBe("42");
    expect(result.current.unreadCount).toBe(1);

    mockUseSocket.mockReturnValue({
      lastNotification: {
        type: "grant_funded",
        payload: { grantId: "99", funder: "GOTHERWALLET" },
        timestamp: "2026-03-01T12:01:00.000Z",
      },
    });
    rerender();

    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    expect(result.current.notifications).toHaveLength(1);
    expect(result.current.notifications[0].grantId).toBe("42");
  });
});
