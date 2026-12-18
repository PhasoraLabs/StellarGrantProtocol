import { beforeEach, describe, expect, it, vi } from "vitest";

const { send, setApiKey } = vi.hoisted(() => ({
  send: vi.fn(),
  setApiKey: vi.fn(),
}));

vi.mock("@sendgrid/mail", () => ({
  default: { send, setApiKey },
}));

import {
  EmailService,
  escapeHtml,
  getEmailTemplate,
} from "../../src/services/email-service";

describe("email service", () => {
  beforeEach(() => {
    send.mockReset();
    setApiKey.mockReset();
  });

  it("escapes HTML metacharacters and handles nullish values", () => {
    expect(escapeHtml(`<img src="x" onerror='alert(1)'>&`)).toBe(
      "&lt;img src=&quot;x&quot; onerror=&#39;alert(1)&#39;&gt;&amp;",
    );
    expect(escapeHtml(null)).toBe("");
    expect(escapeHtml(undefined)).toBe("");
  });

  it("renders escaped grant and milestone content in an email template", () => {
    const template = getEmailTemplate("milestone_approved", {
      grantTitle: `<script>alert("grant")</script>`,
      milestoneTitle: `</b><img src=x>`,
    });

    expect(template.subject).toBe(
      "Milestone Approved: &lt;script&gt;alert(&quot;grant&quot;)&lt;/script&gt;",
    );
    expect(template.html).toContain("&lt;/b&gt;&lt;img src=x&gt;");
    expect(template.html).not.toContain("<script>");
    expect(template.html).not.toContain("<img");
  });

  it("sends rendered email details and propagates transport rejection", async () => {
    const transportError = new Error("SMTP unavailable");
    send.mockRejectedValue(transportError);

    await expect(
      new EmailService().send({
        to: "grantee@example.com",
        event: "grant_funded",
        data: { grantTitle: "Community Garden", amount: "500 XLM" },
      }),
    ).rejects.toBe(transportError);

    expect(send).toHaveBeenCalledWith({
      to: "grantee@example.com",
      from: undefined,
      subject: "Grant Funded: Community Garden",
      html: "<p>Your grant <b>Community Garden</b> has been funded with 500 XLM.</p>",
    });
  });
});