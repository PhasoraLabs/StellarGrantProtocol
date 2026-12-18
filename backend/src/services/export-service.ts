// @ts-ignore
import { Parser } from 'json2csv';

/** Cells starting with these characters are treated as formulas by spreadsheet apps. */
const CSV_FORMULA_PREFIX = /^[=+\-@\t\r]/;

/**
 * Neutralise CSV/formula injection: prefix formula-like values with a single
 * quote so spreadsheet apps render them as text.
 */
export function sanitizeCsvValue(value: unknown): string {
  if (value === null || value === undefined) return "";
  const str = value instanceof Date ? value.toISOString() : String(value);
  return CSV_FORMULA_PREFIX.test(str) ? `'${str}` : str;
}

/** Sanitise text cells only, so numbers and empty cells keep their CSV form. */
function sanitizeTextCell<T>(value: T): T | string {
  return typeof value === "string" ? sanitizeCsvValue(value) : value;
}

export interface DonationCsvRow {
  grantId: number | string;
  grantTitle?: string | null;
  token: string;
  amount: string;
  createdAt: Date | string;
}

export const DONATION_CSV_FIELDS = ["GrantId", "GrantTitle", "Token", "Amount", "CreatedAt"];

export class ExportService {
  /** Serialise a donor's donation history as sanitized CSV (#1614). */
  exportDonationsCsv(rows: DonationCsvRow[]): string {
    const data = rows.map((r) => ({
      GrantId: sanitizeCsvValue(r.grantId),
      GrantTitle: sanitizeCsvValue(r.grantTitle),
      Token: sanitizeCsvValue(r.token),
      Amount: sanitizeCsvValue(r.amount),
      CreatedAt: sanitizeCsvValue(r.createdAt),
    }));
    const parser = new Parser({ fields: DONATION_CSV_FIELDS });
    return parser.parse(data).replace(/\r\n?/g, "\n");
  }

  async exportCsv(grant: any, milestones: any[], contributions: any[]): Promise<string> {
    const data = milestones.map(m => ({
      GrantId: grant.id,
      GrantTitle: grant.title,
      Status: grant.status,
      Recipient: grant.recipient,
      TotalAmount: grant.totalAmount,
      MilestoneIdx: m.idx,
      MilestoneTitle: m.title,
      MilestoneDeadline: m.deadline,
    }));
    
    // if no milestones, at least output grant info
    if (data.length === 0) {
      data.push({
        GrantId: grant.id,
        GrantTitle: grant.title,
        Status: grant.status,
        Recipient: grant.recipient,
        TotalAmount: grant.totalAmount,
        MilestoneIdx: null as any,
        MilestoneTitle: null as any,
        MilestoneDeadline: null as any,
      });
    }

    const parser = new Parser();
    return parser.parse(
      data.map((row) =>
        Object.fromEntries(Object.entries(row).map(([key, value]) => [key, sanitizeTextCell(value)])),
      ),
    ).replace(/\r\n?/g, "\n");
  }

  async exportPdf(grant: any, milestones: any[], contributions: any[]): Promise<Buffer> {
    const PdfPrinter = require('pdfmake');
    const fonts = {
      Helvetica: {
        normal: 'Helvetica',
        bold: 'Helvetica-Bold',
        italics: 'Helvetica-Oblique',
        bolditalics: 'Helvetica-BoldOblique'
      }
    };
    const printer = new PdfPrinter(fonts);

    const docDefinition = {
      defaultStyle: { font: 'Helvetica' },
      content: [
        { text: `Grant: ${grant.title}`, style: 'header' },
        { text: `Status: ${grant.status}` },
        { text: `Recipient: ${grant.recipient}` },
        { text: `Total Amount: ${grant.totalAmount}` },
        { text: ' ', margin: [0, 10, 0, 10] },
        { text: 'Milestones', style: 'subheader' },
        milestones.length > 0 ? {
          table: {
            headerRows: 1,
            widths: ['auto', '*', 'auto'],
            body: [
              ['Idx', 'Title', 'Deadline'],
              ...milestones.map(m => [m.idx?.toString() || '', m.title || '', m.deadline || ''])
            ]
          }
        } : { text: 'No milestones found.' }
      ],
      styles: {
        header: { fontSize: 18, bold: true, margin: [0, 0, 0, 10] },
        subheader: { fontSize: 14, bold: true, margin: [0, 10, 0, 5] }
      }
    };

    const pdfDoc = printer.createPdfKitDocument(docDefinition);
    return new Promise((resolve, reject) => {
      const chunks: Buffer[] = [];
      pdfDoc.on('data', (chunk: Buffer) => chunks.push(chunk));
      pdfDoc.on('end', () => resolve(Buffer.concat(chunks)));
      pdfDoc.on('error', reject);
      pdfDoc.end();
    });
  }
}
export const exportService = new ExportService();
