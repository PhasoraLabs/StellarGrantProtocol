// @vitest-environment jsdom

import { describe, it, expect, vi } from "vitest";
import { render, screen, fireEvent } from "@testing-library/react";
import GrantDetailError from "@/app/grants/[id]/error";
import DashboardError from "@/app/dashboard/error";

describe("app/grants/[id]/error.tsx", () => {
  it("calls reset() and links back to the grants list", () => {
    const reset = vi.fn();
    vi.spyOn(console, "error").mockImplementation(() => {});

    render(<GrantDetailError error={new Error("boom")} reset={reset} />);

    fireEvent.click(screen.getByRole("button", { name: /try again/i }));
    expect(reset).toHaveBeenCalledTimes(1);

    const link = screen.getByRole("link", { name: /back to grants/i });
    expect(link).toHaveAttribute("href", "/grants");
  });
});

describe("app/dashboard/error.tsx", () => {
  it("calls reset() when the retry button is clicked", () => {
    const reset = vi.fn();
    vi.spyOn(console, "error").mockImplementation(() => {});

    render(<DashboardError error={new Error("boom")} reset={reset} />);

    fireEvent.click(screen.getByRole("button", { name: /try again/i }));
    expect(reset).toHaveBeenCalledTimes(1);
  });
});
