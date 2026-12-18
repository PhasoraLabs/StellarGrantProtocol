import { describe, expect, it } from "vitest";
import type { Milestone } from "../../src/entities/Milestone";
import {
  createProofLookup,
  enrichMilestone,
  getDaysUntilDeadline,
  getReminderWindow,
  isMilestoneOverdue,
  summarizeMilestones,
  type EnrichedMilestone,
} from "../../src/utils/milestones";

const NOW = new Date("2025-01-01T12:00:00.000Z");

const makeMilestone = (overrides: Partial<EnrichedMilestone> = {}): EnrichedMilestone => ({
  id: 1,
  grantId: 10,
  idx: 0,
  title: "Design",
  description: null,
  deadline: "2025-01-08T12:00:00.000Z",
  submitted: false,
  submittedAt: null,
  overdue: false,
  daysUntilDeadline: 7,
  ...overrides,
});

describe("milestone helpers", () => {
  it("creates proof lookups scoped by grant and milestone", () => {
    const firstProof = { grantId: 10, milestoneIdx: 0, createdAt: NOW };
    const secondProof = { grantId: 11, milestoneIdx: 0, createdAt: new Date("2025-01-02T00:00:00Z") };
    const lookup = createProofLookup([firstProof, secondProof]);

    expect(lookup.get("10:0")).toBe(firstProof);
    expect(lookup.get("11:0")).toBe(secondProof);
    expect(lookup.has("10:1")).toBe(false);
  });

  it("calculates days by UTC calendar date across a time-of-day boundary", () => {
    expect(getDaysUntilDeadline("2025-01-02T00:01:00.000Z", new Date("2025-01-01T23:59:00.000Z"))).toBe(
      1,
    );
    expect(getDaysUntilDeadline("2024-12-31T23:59:00.000Z", NOW)).toBe(-1);
  });

  it("marks an unsubmitted deadline overdue only after its exact timestamp", () => {
    const deadline = "2025-01-01T12:00:00.000Z";

    expect(isMilestoneOverdue(deadline, false, NOW)).toBe(false);
    expect(isMilestoneOverdue(deadline, false, new Date(NOW.getTime() + 1))).toBe(true);
    expect(isMilestoneOverdue(deadline, true, new Date(NOW.getTime() + 1))).toBe(false);
  });

  it("returns reminders only for supported upcoming windows and skips submitted milestones", () => {
    expect(getReminderWindow("2025-01-08T12:00:00.000Z", false, NOW)).toBe(7);
    expect(getReminderWindow("2025-01-04T12:00:00.000Z", false, NOW)).toBe(3);
    expect(getReminderWindow("2025-01-02T12:00:00.000Z", false, NOW)).toBe(1);
    expect(getReminderWindow("2025-01-03T12:00:00.000Z", false, NOW)).toBeNull();
    expect(getReminderWindow("2025-01-02T12:00:00.000Z", true, NOW)).toBeNull();
  });

  it("enriches a milestone with proof status and deadline state", () => {
    const milestone = {
      id: 5,
      grantId: 10,
      idx: 2,
      title: "Launch",
      description: null,
      deadline: "2025-01-04T12:00:00.000Z",
    } as Milestone;
    const createdAt = new Date("2024-12-31T09:30:00.000Z");

    expect(enrichMilestone(milestone, { createdAt }, NOW)).toMatchObject({
      id: 5,
      submitted: true,
      submittedAt: createdAt.toISOString(),
      overdue: false,
      daysUntilDeadline: 3,
    });
    expect(enrichMilestone(milestone, undefined, NOW)).toMatchObject({
      submitted: false,
      submittedAt: null,
      overdue: false,
    });
  });

  it("summarizes submitted, overdue, upcoming, and next pending deadlines", () => {
    const summary = summarizeMilestones([
      makeMilestone({ id: 1, deadline: "2024-12-31T12:00:00.000Z", overdue: true, daysUntilDeadline: -1 }),
      makeMilestone({ id: 2, deadline: "2025-01-04T12:00:00.000Z", daysUntilDeadline: 3 }),
      makeMilestone({
        id: 3,
        deadline: "2025-01-02T12:00:00.000Z",
        submitted: true,
        submittedAt: "2024-12-31T09:30:00.000Z",
        daysUntilDeadline: 1,
      }),
      makeMilestone({ id: 4, deadline: "2025-01-20T12:00:00.000Z", daysUntilDeadline: 19 }),
    ]);

    expect(summary).toEqual({
      total: 4,
      submitted: 1,
      overdue: 1,
      upcoming: 1,
      nextDeadline: "2024-12-31T12:00:00.000Z",
    });
    expect(summarizeMilestones([])).toEqual({
      total: 0,
      submitted: 0,
      overdue: 0,
      upcoming: 0,
      nextDeadline: null,
    });
  });
});