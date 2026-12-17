import { createRequire } from "node:module";
import path from "node:path";
import { describe, expect, it } from "vitest";

interface OpenApiOperation {
  summary?: string;
  description?: string;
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
    Partial<Record<"get" | "post" | "delete", OpenApiOperation>>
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

describe("roles OpenAPI documentation (#1601)", () => {
  const document = swaggerJsdoc({
    definition: {
      openapi: "3.0.0",
      info: { title: "StellarGrant API", version: "1.0.0" },
    },
    apis: [path.resolve(process.cwd(), "src/routes/roles.ts")],
  });

  it("documents every RBAC role endpoint with summary and responses", () => {
    const operations = [
      ["/roles", "get"],
      ["/roles/permissions", "get"],
      ["/roles/user/{address}", "get"],
      ["/roles/user/{address}/permissions", "get"],
      ["/roles/user/{address}/assign", "post"],
      ["/roles/user/{address}/revoke", "delete"],
      ["/roles/initialize", "post"],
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

  it("documents required permissions and request/response schemas for protected endpoints", () => {
    const assignOp = document.paths["/roles/user/{address}/assign"]?.post;
    expect(assignOp?.description).toContain("users:assign_roles");
    expect(assignOp?.requestBody?.required).toBe(true);
    expect(assignOp?.responses).toHaveProperty("201");
    expect(assignOp?.responses).toHaveProperty("403");
    expect(assignOp?.responses).toHaveProperty("409");

    const revokeOp = document.paths["/roles/user/{address}/revoke"]?.delete;
    expect(revokeOp?.description).toContain("users:assign_roles");
    expect(revokeOp?.requestBody?.required).toBe(true);
    expect(revokeOp?.responses).toHaveProperty("403");

    const initOp = document.paths["/roles/initialize"]?.post;
    expect(initOp?.description).toContain("admin:all");
    expect(initOp?.responses).toHaveProperty("403");

    expect(document.components?.schemas).toHaveProperty("Role");
    expect(document.components?.schemas).toHaveProperty("UserRole");
    expect(document.components?.schemas).toHaveProperty("RoleAssignmentRequest");
  });
});
