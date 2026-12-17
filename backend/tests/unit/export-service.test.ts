import { describe, expect, it } from "vitest";
import { ExportService, sanitizeCsvValue } from "../../src/services/export-service";

const service = new ExportService();
const grant = { id: 1, title: "Grant", status: "Active", recipient: "GREC", totalAmount: 100 };
const milestone = { idx: 0, title: "M1", deadline: "2026-01-01" };
const donation = { grantId: 1, grantTitle: "Grant", token: "XLM", amount: "10", createdAt: "2026-01-01" };

const GRANT_HEADER =
  '"GrantId","GrantTitle","Status","Recipient","TotalAmount","MilestoneIdx","MilestoneTitle","MilestoneDeadline"';
const DONATION_HEADER = '"GrantId","GrantTitle","Token","Amount","CreatedAt"';

describe("sanitizeCsvValue (#1576)", () => {
  it.each(["=1+1", "+1", "-1", "@SUM(A1)", "\tx", "\rx"])("prefixes formula-like value %j", (value) => {
    expect(sanitizeCsvValue(value)).toBe(`'${value}`);
  });

  it.each(["Grant", "a=b", "1-2", ""])("leaves safe value %j alone", (value) => {
    expect(sanitizeCsvValue(value)).toBe(value);
  });
});

describe("ExportService.exportCsv (#1576)", () => {
  it("writes a header and one row per milestone", async () => {
    const csv = await service.exportCsv(grant, [milestone, { ...milestone, idx: 1, title: "M2" }], []);
    expect(csv.split("\n")).toEqual([
      GRANT_HEADER,
      '1,"Grant","Active","GREC",100,0,"M1","2026-01-01"',
      '1,"Grant","Active","GREC",100,1,"M2","2026-01-01"',
    ]);
  });

  it("still exports the grant when there are no milestones", async () => {
    const csv = await service.exportCsv(grant, [], []);
    expect(csv.split("\n")).toEqual([GRANT_HEADER, '1,"Grant","Active","GREC",100,,,']);
  });

  it("escapes spreadsheet formulas in grant and milestone text", async () => {
    const csv = await service.exportCsv(
      { ...grant, title: "=1+1" },
      [{ ...milestone, title: "@SUM(A1)" }],
      [],
    );
    expect(csv).toContain(`"'=1+1"`);
    expect(csv).toContain(`"'@SUM(A1)"`);
  });

  it("quotes commas, newlines and double quotes", async () => {
    const csv = await service.exportCsv({ ...grant, title: 'a, "b"\nc' }, [milestone], []);
    expect(csv).toContain('"a, ""b""\nc"');
  });
});

describe("ExportService.exportDonationsCsv (#1576)", () => {
  it("writes only the header for an empty array", () => {
    expect(service.exportDonationsCsv([])).toBe(DONATION_HEADER);
  });

  it("escapes formulas and quotes commas and newlines", () => {
    const csv = service.exportDonationsCsv([{ ...donation, grantTitle: "=A1,B1\nC1" }]);
    expect(csv).toBe(`${DONATION_HEADER}\n"1","'=A1,B1\nC1","XLM","10","2026-01-01"`);
  });
});
