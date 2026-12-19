import { describe, it, expect } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useFocusTrap } from "@/hooks/useFocusTrap";

function TrapHarness({
  active,
  empty = false,
}: {
  active: boolean;
  empty?: boolean;
}) {
  const ref = useFocusTrap<HTMLDivElement>(active);

  return (
    <div>
      <button type="button">Outside Trigger</button>
      <div ref={ref} tabIndex={-1} data-testid="trap-container">
        {!empty && (
          <>
            <button type="button">First</button>
            <button type="button" disabled>
              Disabled
            </button>
            <input aria-label="Middle input" />
            <a href="#last">Last Link</a>
          </>
        )}
      </div>
    </div>
  );
}

describe("useFocusTrap", () => {
  it("focuses the first focusable element on activate and cycles Tab / Shift+Tab within the container", async () => {
    const user = userEvent.setup();
    render(<TrapHarness active={true} />);

    const first = screen.getByRole("button", { name: "First" });
    const middle = screen.getByLabelText("Middle input");
    const last = screen.getByRole("link", { name: "Last Link" });

    expect(document.activeElement).toBe(first);

    // Tab skips disabled button -> moves to input
    await user.tab();
    expect(document.activeElement).toBe(middle);

    // Tab -> moves to last link
    await user.tab();
    expect(document.activeElement).toBe(last);

    // Tab on last element -> wraps back to first
    await user.tab();
    expect(document.activeElement).toBe(first);

    // Shift+Tab on first element -> wraps back to last
    await user.tab({ shift: true });
    expect(document.activeElement).toBe(last);
  });

  it("restores focus to the previously focused element when deactivated", async () => {
    const user = userEvent.setup();
    const { rerender } = render(<TrapHarness active={false} />);

    const trigger = screen.getByRole("button", { name: "Outside Trigger" });
    trigger.focus();
    expect(document.activeElement).toBe(trigger);

    rerender(<TrapHarness active={true} />);
    expect(document.activeElement).toBe(
      screen.getByRole("button", { name: "First" }),
    );

    rerender(<TrapHarness active={false} />);
    expect(document.activeElement).toBe(trigger);

    // When inactive, Tab is not trapped inside the container
    await user.tab();
    expect(document.activeElement).not.toBe(trigger);
  });

  it("focuses the container itself and keeps Tab contained when there are no focusable children", async () => {
    const user = userEvent.setup();
    render(<TrapHarness active={true} empty={true} />);

    const container = screen.getByTestId("trap-container");
    expect(document.activeElement).toBe(container);

    await user.tab();
    expect(document.activeElement).toBe(container);
  });
});
