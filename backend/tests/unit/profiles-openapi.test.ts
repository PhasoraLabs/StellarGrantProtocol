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
      headers?: Record<string, unknown>;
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
    Partial<Record<"get" | "patch", OpenApiOperation>>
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

describe("profiles OpenAPI documentation (#1600)", () => {
  const document = swaggerJsdoc({
    definition: {
      openapi: "3.0.0",
      info: { title: "StellarGrant API", version: "1.0.0" },
    },
    apis: [path.resolve(process.cwd(), "src/routes/profiles.ts")],
  });

  it("documents GET /profiles/{address} including ETag and If-None-Match headers", () => {
    const getOp = document.paths["/profiles/{address}"]?.get;
    expect(getOp?.summary).toBeTruthy();

    const params = getOp?.parameters ?? [];
    expect(params).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ in: "path", name: "address", required: true }),
        expect.objectContaining({ in: "header", name: "If-None-Match", required: false }),
      ]),
    );

    expect(getOp?.responses?.["200"]?.headers).toHaveProperty("ETag");
    expect(getOp?.responses).toHaveProperty("304");
    expect(getOp?.responses).toHaveProperty("400");
    expect(getOp?.responses).toHaveProperty("404");
  });

  it("documents PATCH /profiles/me with request body schema", () => {
    const patchOp = document.paths["/profiles/me"]?.patch;
    expect(patchOp?.summary).toBeTruthy();
    expect(patchOp?.requestBody?.required).toBe(true);

    const requestSchema = patchOp?.requestBody?.content?.["application/json"]?.schema as {
      $ref?: string;
    };
    expect(requestSchema?.$ref).toBe("#/components/schemas/ProfileUpdateRequest");

    const updateSchema = document.components?.schemas?.ProfileUpdateRequest as {
      required?: string[];
      properties?: Record<string, unknown>;
    };
    expect(updateSchema?.required).toEqual(
      expect.arrayContaining(["address", "signature", "nonce", "timestamp"]),
    );
    expect(updateSchema?.properties).toHaveProperty("bio");
    expect(updateSchema?.properties).toHaveProperty("profilePictureUrl");
    expect(updateSchema?.properties).toHaveProperty("githubUrl");
    expect(updateSchema?.properties).toHaveProperty("twitterUrl");
    expect(updateSchema?.properties).toHaveProperty("linkedinUrl");

    expect(patchOp?.responses).toHaveProperty("200");
    expect(patchOp?.responses).toHaveProperty("400");
    expect(patchOp?.responses).toHaveProperty("401");
  });
});
