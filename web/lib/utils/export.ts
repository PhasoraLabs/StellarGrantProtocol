import type { Grant, Milestone } from "@/types";

export interface FunderRecord {
  address: string;
  amount: bigint;
  token: string;
  timestamp: string;
}

function slugifyTitle(title: string): string {
  return title.toLowerCase().replace(/[^a-z0-9]+/g, "-").slice(0, 30);
}

function triggerDownload(blob: Blob, filename: string): void {
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  a.click();
  URL.revokeObjectURL(url);
}

function milestoneStatus(m: Milestone): string {
  if (m.paid) return "paid";
  if (m.approved) return "approved";
  if (m.submitted) return "submitted";
  return "pending";
}

function escapeCsvValue(value: string | number, alwaysQuote = false): string {
  const text = String(value);
  if (!alwaysQuote && !/[",\r\n]/.test(text)) return text;
  return `"${text.replace(/"/g, '""')}"`;
}

export function exportGrantAsJSON(grant: Grant, milestones: Milestone[]): void {
  const data = {
    exportedAt: new Date().toISOString(),
    grant: {
      id: grant.id,
      title: grant.title,
      owner: grant.owner,
      recipient: grant.recipient,
      budget: grant.budget.toString(),
      funded: grant.funded.toString(),
      token: grant.token,
      status: grant.status,
      deadline: new Date(Number(grant.deadline) * 1000).toISOString(),
      createdAt: new Date(Number(grant.created_at) * 1000).toISOString(),
      reviewers: grant.reviewers,
    },
    milestones: milestones.map((m) => ({
      index: m.idx,
      title: m.title,
      description: m.description,
      reward: m.amount?.toString() ?? "0",
      token: m.token,
      status: milestoneStatus(m),
      proofHash: m.proof_hash,
      submittedAt: m.submitted_at
        ? new Date(Number(m.submitted_at) * 1000).toISOString()
        : null,
      paidAt: m.paid_at ? new Date(Number(m.paid_at) * 1000).toISOString() : null,
    })),
  };

  const blob = new Blob([JSON.stringify(data, null, 2)], {
    type: "application/json",
  });
  const slug = slugifyTitle(grant.title);
  const date = new Date().toISOString().slice(0, 10);
  triggerDownload(blob, `stellargrant-${grant.id}-${slug}-${date}.json`);
}

export function exportGrantAsCSV(grant: Grant, milestones: Milestone[]): void {
  const header = [
    "Index",
    "Title",
    "Reward (stroops)",
    "Token",
    "Status",
    "Proof Hash",
    "Submitted At",
    "Paid At",
  ].join(",");

  const rows = milestones.map((m) =>
    [
      escapeCsvValue(m.idx),
      escapeCsvValue(m.title, true),
      escapeCsvValue(m.amount?.toString() ?? "0"),
      escapeCsvValue(m.token ?? "native"),
      escapeCsvValue(milestoneStatus(m)),
      escapeCsvValue(m.proof_hash ?? ""),
      escapeCsvValue(
        m.submitted_at
          ? new Date(Number(m.submitted_at) * 1000).toISOString()
          : "",
      ),
      escapeCsvValue(
        m.paid_at ? new Date(Number(m.paid_at) * 1000).toISOString() : "",
      ),
    ].join(",")
  );

  const csv = [header, ...rows].join("\n");
  const blob = new Blob([csv], { type: "text/csv" });
  triggerDownload(blob, `stellargrant-${grant.id}-milestones.csv`);
}

const GRANT_STATUS_LABELS: Record<number, string> = {
  0: "Pending",
  1: "Active",
  2: "In Progress",
  3: "Completed",
  4: "Cancelled",
  5: "Disputed",
};

export function exportDashboardActivityAsCSV(
  grants: Grant[],
  activityLabel: string,
): void {
  const header = [
    "ID",
    "Title",
    "Activity",
    "Status",
    "Funded (stroops)",
    "Budget (stroops)",
    "Token",
    "Deadline",
    "Owner",
    "Recipient",
  ].join(",");

  const rows = grants.map((g) =>
    [
      escapeCsvValue(g.id),
      escapeCsvValue(g.title, true),
      escapeCsvValue(activityLabel),
      escapeCsvValue(
        GRANT_STATUS_LABELS[Number(g.status)] ?? String(g.status),
      ),
      escapeCsvValue(g.funded.toString()),
      escapeCsvValue(g.budget.toString()),
      escapeCsvValue(g.token ?? "native"),
      escapeCsvValue(
        g.deadline ? new Date(Number(g.deadline) * 1000).toISOString() : "",
      ),
      escapeCsvValue(g.owner),
      escapeCsvValue(g.recipient),
    ].join(",")
  );

  const csv = [header, ...rows].join("\n");
  const blob = new Blob([csv], { type: "text/csv" });
  const slug = slugifyTitle(activityLabel) || "activity";
  const date = new Date().toISOString().slice(0, 10);
  triggerDownload(blob, `stellargrant-dashboard-${slug}-${date}.csv`);
}

export function exportFundersAsCSV(funders: FunderRecord[]): void {
  const header = ["Address", "Amount (stroops)", "Token", "Timestamp"].join(",");

  const rows = funders.map((f) =>
    [
      escapeCsvValue(f.address),
      escapeCsvValue(f.amount.toString()),
      escapeCsvValue(f.token),
      escapeCsvValue(f.timestamp),
    ].join(",")
  );

  const csv = [header, ...rows].join("\n");
  const blob = new Blob([csv], { type: "text/csv" });
  // grant id is not available here so use a generic name
  triggerDownload(blob, `stellargrant-funders.csv`);
}
