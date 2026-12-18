import type { NextFunction, Request, Response } from "express";
import { afterEach, describe, expect, it, vi } from "vitest";
import { env } from "../../src/config/env";
import { logger } from "../../src/config/logger";
import {
  BadRequestError,
  ConflictError,
  ForbiddenError,
  NotFoundError,
  RateLimitError,
  UnauthorizedError,
} from "../../src/utils/errors";
import { errorHandler, notFoundHandler } from "../../src/middlewares/error-handler";

const makeRequest = () =>
  ({
    headers: { "x-request-id": "request-123" },
    method: "GET",
    path: "/missing",
  }) as unknown as Request;

const makeResponse = () =>
  ({
    status: vi.fn().mockReturnThis(),
    json: vi.fn().mockReturnThis(),
  }) as unknown as Response & {
    status: ReturnType<typeof vi.fn>;
    json: ReturnType<typeof vi.fn>;
  };

afterEach(() => {
  vi.restoreAllMocks();
  env.nodeEnv = "development";
});

describe("errorHandler", () => {
  it.each([
    ["400", new BadRequestError("Bad input"), 400, "BAD_REQUEST"],
    ["401", new UnauthorizedError("Sign in required"), 401, "UNAUTHORIZED"],
    ["403", new ForbiddenError("Access denied"), 403, "FORBIDDEN"],
    ["404", new NotFoundError("Grant not found"), 404, "NOT_FOUND"],
    ["409", new ConflictError("Already exists"), 409, "CONFLICT"],
    ["429", new RateLimitError("Slow down"), 429, "RATE_LIMIT_EXCEEDED"],
  ])("maps an AppError with status %s to its JSON response", (_label, error, status, code) => {
    const request = makeRequest();
    const response = makeResponse();
    const next = vi.fn() as unknown as NextFunction;

    errorHandler(error, request, response, next);

    expect(response.status).toHaveBeenCalledWith(status);
    expect(response.json).toHaveBeenCalledWith({ error: true, code, message: error.message });
  });

  it("returns a generic 500 for unexpected errors in production without exposing stack details", () => {
    env.nodeEnv = "production";
    const request = makeRequest();
    const response = makeResponse();
    const next = vi.fn() as unknown as NextFunction;
    const loggerError = vi.spyOn(logger, "error").mockImplementation(() => logger);
    const error = new Error("database password leaked internally");

    errorHandler(error, request, response, next);

    expect(response.status).toHaveBeenCalledWith(500);
    expect(response.json).toHaveBeenCalledWith({
      error: true,
      code: "INTERNAL_ERROR",
      message: "Internal server error",
    });
    expect(JSON.stringify(response.json.mock.calls)).not.toContain(error.message);
    expect(loggerError).toHaveBeenCalledWith(expect.objectContaining({ stack: undefined }));
  });

  it("returns a generic 500 for non-Error thrown values", () => {
    const response = makeResponse();

    errorHandler("unexpected", makeRequest(), response, vi.fn() as unknown as NextFunction);

    expect(response.status).toHaveBeenCalledWith(500);
    expect(response.json).toHaveBeenCalledWith({
      error: true,
      code: "INTERNAL_ERROR",
      message: "Internal server error",
    });
  });
});

describe("notFoundHandler", () => {
  it("returns a structured 404 response with the request method and path", () => {
    const response = makeResponse();

    notFoundHandler(makeRequest(), response);

    expect(response.status).toHaveBeenCalledWith(404);
    expect(response.json).toHaveBeenCalledWith({
      error: true,
      code: "NOT_FOUND",
      message: "Route GET /missing not found",
    });
  });
});