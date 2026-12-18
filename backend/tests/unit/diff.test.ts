import { describe, expect, it } from "vitest";
import { computeDiff } from "../../src/utils/diff";

describe("computeDiff", () => {
  it("reports changed nested objects as before-and-after values", () => {
    const before = { profile: { name: "Ada", active: true }, count: 1 };
    const after = { profile: { name: "Ada", active: false }, count: 1 };

    expect(computeDiff(before, after)).toEqual({
      profile: {
        from: { name: "Ada", active: true },
        to: { name: "Ada", active: false },
      },
    });
  });

  it("returns an empty diff for unchanged snapshots", () => {
    const snapshot = { title: "Grant", metadata: { tags: ["stellar", "community"] } };

    expect(computeDiff(snapshot, JSON.parse(JSON.stringify(snapshot)))).toEqual({});
  });

  it("includes added and removed keys", () => {
    expect(computeDiff({ removed: true, stable: 1 }, { added: true, stable: 1 })).toEqual({
      removed: { from: true, to: undefined },
      added: { from: undefined, to: true },
    });
  });

  it("returns the new snapshot when there is no previous snapshot", () => {
    const next = { created: true };

    expect(computeDiff(null, next)).toBe(next);
  });
});