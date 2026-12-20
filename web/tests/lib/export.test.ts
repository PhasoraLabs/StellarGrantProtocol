// @vitest-environment jsdom

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Grant, Milestone } from "@/types";
import {
  exportDashboardActivityAsCSV,
  exportFundersAsCSV,
  exportGrantAsCSV,
} from "@/lib/utils/export";
import type { FunderRecord } from "@/lib/utils/export";

const createObjectURL = vi.fn((blob: Blob) => {
  void blob;
  return "blob:test-export";
});
const revokeObjectURL = vi.fn();
const originalCreateObjectURL = Object.getOwnPropertyDescriptor(
  URL,
  "createObjectURL",
);
const originalRevokeObjectURL = Object.getOwnPropertyDescriptor(
  URL,
  "revokeObjectURL",
);

const grant: Grant = {
  id: "42",
  owner: "GOWNER",
  recipient: "GRECIPIENT",
  title: "Test grant",
  description: "Test description",
  budget: 100n,
  funded: 0n,
  deadline: 0n,
  status: 1,
  milestones: 1,
  reviewers: [],
  created_at: 0n,
};

const milestone: Milestone = {
  idx: 0,
  title: 'Design, "phase"\nreview',
  description: "Complete the design",
  proof_hash: "hash,with-comma",
  submitted: true,
  approved: false,
  paid: false,
  submitted_at: 1n,
  approved_at: null,
  paid_at: null,
  amount: 100n,
};

async function readBlob(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error);
    reader.readAsText(blob);
  });
}

beforeEach(() => {
  createObjectURL.mockClear();
  revokeObjectURL.mockClear();
  Object.defineProperty(URL, "createObjectURL", {
    configurable: true,
    value: createObjectURL,
  });
  Object.defineProperty(URL, "revokeObjectURL", {
    configurable: true,
    value: revokeObjectURL,
  });
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
});

afterEach(() => {
  vi.restoreAllMocks();
  if (originalCreateObjectURL) {
    Object.defineProperty(URL, "createObjectURL", originalCreateObjectURL);
  } else {
    Reflect.deleteProperty(URL, "createObjectURL");
  }
  if (originalRevokeObjectURL) {
    Object.defineProperty(URL, "revokeObjectURL", originalRevokeObjectURL);
  } else {
    Reflect.deleteProperty(URL, "revokeObjectURL");
  }
});

describe("exportGrantAsCSV", () => {
  it("keeps the documented column order and escapes CSV values", async () => {
    exportGrantAsCSV(grant, [milestone]);

    const blob = createObjectURL.mock.calls[0]?.[0];
    expect(blob).toBeInstanceOf(Blob);
    expect(blob?.type).toBe("text/csv");
    const csv = await readBlob(blob!);
    expect(csv.split("\n")[0]).toBe(
      "Index,Title,Reward (stroops),Token,Status,Proof Hash,Submitted At,Paid At",
    );
    expect(csv).toContain(
      '0,"Design, ""phase""\nreview",100,native,submitted,"hash,with-comma",1970-01-01T00:00:01.000Z,',
    );
  });

  it("triggers and revokes the generated blob download URL", () => {
    exportGrantAsCSV(grant, [milestone]);

    expect(HTMLAnchorElement.prototype.click).toHaveBeenCalledOnce();
    expect(createObjectURL).toHaveBeenCalledOnce();
    expect(revokeObjectURL).toHaveBeenCalledWith("blob:test-export");
  });
});

describe("exportDashboardActivityAsCSV", () => {
  it("writes activity rows with the documented header and escapes values", async () => {
    const activityGrant: Grant = {
      ...grant,
      title: 'Research, "phase"\nreview',
      funded: 40n,
      status: 1,
      token: "GToken",
      deadline: 1_700_000_000n,
    };

    exportDashboardActivityAsCSV([activityGrant], "Grants I Fund");

    const blob = createObjectURL.mock.calls[0]?.[0];
    expect(blob).toBeInstanceOf(Blob);
    expect(blob?.type).toBe("text/csv");
    const csv = await readBlob(blob!);
    expect(csv.split("\n")[0]).toBe(
      "ID,Title,Activity,Status,Funded (stroops),Budget (stroops),Token,Deadline,Owner,Recipient",
    );
    expect(csv).toContain(
      '42,"Research, ""phase""\nreview",Grants I Fund,Active,40,100,GToken,2023-11-14T22:13:20.000Z,GOWNER,GRECIPIENT',
    );
  });

  it("falls back to native token and numeric status for unknown values", async () => {
    const unknown: Grant = { ...grant, status: 99, deadline: 0n };

    exportDashboardActivityAsCSV([unknown], "My Grants");

    const blob = createObjectURL.mock.calls[0]?.[0];
    const csv = await readBlob(blob!);
    expect(csv).toContain(",99,0,100,native,,GOWNER,GRECIPIENT");
  });
});

describe("exportFundersAsCSV", () => {
  it("uses the funder header order and escapes values containing commas", async () => {
    const funder: FunderRecord = {
      address: "GADDRESS,ALIAS",
      amount: 25n,
      token: "XLM",
      timestamp: "2026-01-01T00:00:00Z",
    };

    exportFundersAsCSV([funder]);

    const blob = createObjectURL.mock.calls[0]?.[0];
    expect(blob).toBeInstanceOf(Blob);
    const csv = await readBlob(blob!);
    expect(csv.split("\n")[0]).toBe("Address,Amount (stroops),Token,Timestamp");
    expect(csv.split("\n")[1]).toBe('"GADDRESS,ALIAS",25,XLM,2026-01-01T00:00:00Z');
  });
});
