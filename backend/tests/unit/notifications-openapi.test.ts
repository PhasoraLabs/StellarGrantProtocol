import { createRequire } from "node:module";
import path from "node:path";
import { describe, expect, it } from "vitest";

interface OpenApiParameter {
  in: string;
  name: string;
  required?: boolean;
}

interface OpenApiOperation {
  summary?: string;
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
    Partial<Record<"get" | "post" | "put", OpenApiOperation>>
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

describe("notifications OpenAPI documentation (#1599)", () => {
  const document = swaggerJsdoc({
    definition: {
      openapi: "3.0.0",
      info: { title: "StellarGrant API", version: "1.0.0" },
    },
    apis: [path.resolve(process.cwd(), "src/routes/notifications.ts")],
  });

  it("documents POST /notifications/read-all, PUT /notifications/preferences, and GET /notifications/preferences/{address}", () => {
    const operations = [
      ["/notifications/read-all", "post"],
      ["/notifications/preferences", "put"],
      ["/notifications/preferences/{address}", "get"],
    ] as const;

    for (const [endpoint, method] of operations) {
      const operation = document.paths[endpoint]?.[method];
      expect(operation?.summary, `${method.toUpperCase()} ${endpoint} missing summary`).toBeTruthy();
      expect(
        Object.keys(operation?.responses ?? {}),
        `${method.toUpperCase()} ${endpoint} missing responses`,
      ).not.toHaveLength(0);

      const headerNames = (operation?.parameters ?? [])
        .filter((p) => p.in === "header")
        .map((p) => p.name);
      expect(headerNames).toEqual(
        expect.arrayContaining([
          "x-stellar-address",
          "x-stellar-signature",
          "x-stellar-nonce",
          "x-stellar-timestamp",
        ]),
      );
    }
  });

  it("documents request and response schemas for notification preferences", () => {
    const readAllOp = document.paths["/notifications/read-all"]?.post;
    expect(readAllOp?.responses).toHaveProperty("200");
    expect(readAllOp?.responses).toHaveProperty("401");
    expect(readAllOp?.responses).toHaveProperty("503");

    const putPrefsOp = document.paths["/notifications/preferences"]?.put;
    expect(putPrefsOp?.requestBody?.required).toBe(true);
    expect(putPrefsOp?.responses).toHaveProperty("200");
    expect(putPrefsOp?.responses).toHaveProperty("400");
    expect(putPrefsOp?.responses).toHaveProperty("403");

    const getPrefsOp = document.paths["/notifications/preferences/{address}"]?.get;
    expect(getPrefsOp?.parameters).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ in: "path", name: "address", required: true }),
      ]),
    );
    expect(getPrefsOp?.responses).toHaveProperty("200");
    expect(getPrefsOp?.responses).toHaveProperty("403");

    expect(document.components?.schemas).toHaveProperty("NotificationPreferences");
    expect(document.components?.schemas).toHaveProperty("UpdateNotificationPreferencesRequest");
  });
});
