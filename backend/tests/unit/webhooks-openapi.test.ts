import { createRequire } from "node:module";
import path from "node:path";
import { describe, expect, it } from "vitest";

interface OpenApiParameter {
  in: string;
  name: string;
  required?: boolean;
  schema?: Record<string, unknown>;
}

interface OpenApiOperation {
  summary?: string;
  description?: string;
  parameters?: OpenApiParameter[];
  requestBody?: {
    required?: boolean;
    content?: Record<string, { schema?: Record<string, unknown> }>;
  };
  responses?: Record<
    string,
    {
      description?: string;
      content?: Record<string, { schema?: Record<string, unknown> }>;
    }
  >;
}

interface OpenApiDocument {
  components?: {
    schemas?: Record<string, Record<string, unknown>>;
  };
  paths: Record<
    string,
    Partial<Record<"get" | "post" | "patch" | "delete", OpenApiOperation>>
  >;
}

type SwaggerJsdoc = (options: {
  definition: { openapi: string; info: { title: string; version: string } };
  apis: string[];
}) => OpenApiDocument;

const requireFromBackend = createRequire(
  path.resolve(process.cwd(), "package.json"),
);
const swaggerJsdoc = requireFromBackend("swagger-jsdoc") as SwaggerJsdoc;

describe("webhooks OpenAPI documentation (#1602)", () => {
  const document = swaggerJsdoc({
    definition: {
      openapi: "3.0.0",
      info: { title: "StellarGrant API", version: "1.0.0" },
    },
    apis: [path.resolve(process.cwd(), "src/routes/webhooks.ts")],
  });

  it("documents every webhook endpoint with a summary and responses", () => {
    const operations = [
      ["/webhooks", "get"],
      ["/webhooks", "post"],
      ["/webhooks/{id}", "get"],
      ["/webhooks/{id}", "patch"],
      ["/webhooks/{id}", "delete"],
      ["/webhooks/{id}/logs", "get"],
      ["/webhooks/test", "post"],
      ["/webhooks/admin/all", "get"],
    ] as const;

    for (const [endpoint, method] of operations) {
      const operation = document.paths[endpoint]?.[method];
      expect(operation?.summary, `${method.toUpperCase()} ${endpoint} missing summary`).toBeTruthy();
      expect(
        Object.keys(operation?.responses ?? {}),
        `${method.toUpperCase()} ${endpoint} missing responses`,
      ).not.toHaveLength(0);
    }
  });

  it("documents webhook registration request payload and signature verification headers", () => {
    const registerOp = document.paths["/webhooks"]?.post;
    expect(registerOp?.requestBody?.required).toBe(true);
    const bodySchema = registerOp?.requestBody?.content?.["application/json"]?.schema as {
      required?: string[];
      properties?: Record<string, unknown>;
    };
    expect(bodySchema?.required).toEqual(expect.arrayContaining(["targetUrl", "secretKey", "events"]));
    expect(bodySchema?.properties).toHaveProperty("targetUrl");
    expect(bodySchema?.properties).toHaveProperty("secretKey");
    expect(bodySchema?.properties).toHaveProperty("events");
    expect(registerOp?.responses).toHaveProperty("201");
    expect(registerOp?.responses).toHaveProperty("422");

    const sigHeadersSchema = document.components?.schemas?.WebhookSignatureHeaders as {
      properties?: Record<string, unknown>;
    };
    expect(sigHeadersSchema?.properties).toHaveProperty("X-Webhook-Signature");
    expect(sigHeadersSchema?.properties).toHaveProperty("X-Webhook-Event");
    expect(sigHeadersSchema?.properties).toHaveProperty("X-Webhook-Id");
    expect(sigHeadersSchema?.properties).toHaveProperty("X-Webhook-Timestamp");

    const testOp = document.paths["/webhooks/test"]?.post;
    expect(testOp?.description).toContain("X-Webhook-Signature");
  });

  it("documents delivery log pagination parameters and response schema", () => {
    const logsOp = document.paths["/webhooks/{id}/logs"]?.get;
    const paramNames = (logsOp?.parameters ?? []).map((p) => p.name);
    expect(paramNames).toEqual(expect.arrayContaining(["id", "page", "limit"]));

    const responseSchema = logsOp?.responses?.["200"]?.content?.["application/json"]?.schema as {
      properties?: {
        pagination?: {
          properties?: Record<string, unknown>;
        };
      };
    };
    expect(responseSchema?.properties?.pagination?.properties).toHaveProperty("page");
    expect(responseSchema?.properties?.pagination?.properties).toHaveProperty("limit");
    expect(responseSchema?.properties?.pagination?.properties).toHaveProperty("total");
    expect(responseSchema?.properties?.pagination?.properties).toHaveProperty("pages");
  });
});
