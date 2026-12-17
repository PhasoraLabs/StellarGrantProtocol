import path from "node:path";
import { describe, expect, it } from "vitest";

interface OpenApiParameter {
  in: string;
  name: string;
  required?: boolean;
}

interface OpenApiOperation {
  description?: string;
  parameters?: OpenApiParameter[];
  requestBody?: unknown;
  responses?: Record<string, unknown>;
}

type OpenApiMethod = "get" | "post" | "patch" | "delete";

interface OpenApiSpec {
  paths?: Record<string, Partial<Record<OpenApiMethod, OpenApiOperation>>>;
}

const swaggerJsdoc = require("swagger-jsdoc") as (options: {
  definition: {
    openapi: string;
    info: { title: string; version: string };
  };
  apis: string[];
}) => OpenApiSpec;

const spec = swaggerJsdoc({
  definition: {
    openapi: "3.0.0",
    info: { title: "Route documentation tests", version: "1.0.0" },
  },
  apis: [
    "grant-drafts.ts",
    "dashboard.ts",
    "grant-reviewers.ts",
    "contributors.ts",
  ].map((file) => path.resolve(__dirname, "../../src/routes", file)),
});

const operation = (route: string, method: OpenApiMethod) =>
  spec.paths?.[route]?.[method];

describe("route OpenAPI documentation", () => {
  it("documents grant draft create, read, update, delete, and signed listing", () => {
    expect(operation("/grants/draft", "post")).toBeDefined();
    expect(operation("/grants/draft/{id}", "get")).toBeDefined();
    expect(operation("/grants/draft/{id}", "patch")).toBeDefined();
    expect(operation("/grants/draft/{id}", "delete")).toBeDefined();

    const listDrafts = operation("/grants/users/{address}/drafts", "get");
    expect(listDrafts?.parameters).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ in: "header", name: "x-stellar-address", required: true }),
        expect.objectContaining({ in: "header", name: "x-stellar-signature", required: true }),
        expect.objectContaining({ in: "header", name: "x-stellar-nonce", required: true }),
        expect.objectContaining({ in: "header", name: "x-stellar-timestamp", required: true }),
      ]),
    );
  });

  it("documents the dashboard address, response summary, and uncached behavior", () => {
    const dashboard = operation("/dashboard/{address}", "get");

    expect(dashboard?.parameters).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ in: "path", name: "address", required: true }),
      ]),
    );
    expect(dashboard?.responses?.["200"]).toBeDefined();
    expect(JSON.stringify(dashboard?.responses?.["200"])).toContain("upcomingCount");
    expect(JSON.stringify(dashboard?.responses?.["200"])).toContain("overdueCount");
    expect(dashboard?.description).toMatch(/does not use a response cache/i);
  });

  it("documents reviewer listing, assignment, and removal outcomes", () => {
    expect(operation("/grant_reviewers/grant/{grantId}", "get")).toBeDefined();
    expect(operation("/grant_reviewers/{id}", "delete")).toBeDefined();

    const assignReviewer = operation("/grant_reviewers", "post");
    expect(assignReviewer?.responses).toEqual(
      expect.objectContaining({ "400": expect.anything(), "403": expect.anything(), "404": expect.anything() }),
    );
  });

  it("documents contributor listing and address-based statistics with not-found behavior", () => {
    expect(operation("/contributors", "get")).toBeDefined();

    const contributor = operation("/contributors/{address}", "get");
    expect(contributor?.parameters).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ in: "path", name: "address", required: true }),
      ]),
    );
    expect(contributor?.responses).toEqual(
      expect.objectContaining({ "200": expect.anything(), "404": expect.anything() }),
    );
    expect(JSON.stringify(contributor?.responses?.["200"])).toContain("reputationScore");
    expect(JSON.stringify(contributor?.responses?.["200"])).toContain("approvalRate");
  });
});
