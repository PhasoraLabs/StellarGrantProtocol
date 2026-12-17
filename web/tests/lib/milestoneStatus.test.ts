import { describe, expect, it } from "vitest";
import type { Milestone } from "@/types";
import {
  getMilestoneNodeClass,
  getMilestoneStatus,
  getMilestoneStatusClass,
  type MilestoneStatus,
} from "@/lib/utils/milestoneStatus";

function makeMilestone(overrides: Partial<Milestone> = {}): Milestone {
  return {
    idx: 0,
    title: "Milestone",
    description: "Description",
    proof_hash: null,
    submitted: false,
    approved: false,
    paid: false,
    submitted_at: null,
    approved_at: null,
    paid_at: null,
    ...overrides,
  };
}

describe("getMilestoneStatus", () => {
  it.each([
    ["Paid", { paid: true, approved: true, submitted: true }],
    ["Approved", { approved: true, submitted: true }],
    ["Submitted", { submitted: true }],
    ["Overdue", { overdue: true }],
    ["Due Soon", { daysUntilDeadline: 7 }],
    ["Due Soon", { daysUntilDeadline: 0 }],
    ["Pending", { daysUntilDeadline: 8 }],
    ["Pending", {}],
  ] as const)("returns %s for the corresponding milestone state", (expected, state) => {
    expect(getMilestoneStatus(makeMilestone(state))).toBe(expected);
  });

  it("treats a milestone with no deadline metadata as pending", () => {
    expect(getMilestoneStatus(makeMilestone({ daysUntilDeadline: undefined }))).toBe(
      "Pending",
    );
  });
});

describe("milestone status badge and node classes", () => {
  it.each([
    ["Paid", "bg-success/20 text-success border-success/40", "bg-success border-success"],
    [
      "Approved",
      "bg-accent-secondary/20 text-accent-secondary border-accent-secondary/40",
      "bg-accent-secondary border-accent-secondary",
    ],
    ["Submitted", "bg-warning/20 text-warning border-warning/40", "bg-warning border-warning"],
    ["Rejected", "bg-danger/20 text-danger border-danger/40", "bg-danger border-danger"],
    ["Overdue", "bg-danger/20 text-danger border-danger/40", "bg-danger border-danger"],
    ["Due Soon", "bg-warning/15 text-warning border-warning/30", "bg-warning border-warning"],
    ["Pending", "bg-surface text-text-muted border-border-color", "bg-bg-primary border-border-color"],
  ] as const)(
    "maps %s to its badge and node classes",
    (status, badgeClass, nodeClass) => {
      expect(getMilestoneStatusClass(status)).toBe(badgeClass);
      expect(getMilestoneNodeClass(status)).toBe(nodeClass);
    },
  );

  it("falls back to pending styles for unknown runtime statuses", () => {
    const unknownStatus = "Unknown" as MilestoneStatus;
    expect(getMilestoneStatusClass(unknownStatus)).toBe(
      "bg-surface text-text-muted border-border-color",
    );
    expect(getMilestoneNodeClass(unknownStatus)).toBe(
      "bg-bg-primary border-border-color",
    );
  });
});
