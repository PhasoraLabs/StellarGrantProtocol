import type { NextFunction, Request, Response } from "express";
import { describe, expect, it, vi } from "vitest";
import { z } from "zod";
import {
  validateBody,
  validateParams,
  validateQuery,
  validateRequest,
} from "../../src/middlewares/validation-middleware";

const makeResponse = () =>
  ({
    status: vi.fn().mockReturnThis(),
    json: vi.fn().mockReturnThis(),
  }) as unknown as Response;

describe("validation middleware", () => {
  it("passes parsed body data to next", () => {
    const request = { body: { amount: "12" } } as unknown as Request;
    const response = makeResponse();
    const next = vi.fn() as unknown as NextFunction;

    validateBody(z.object({ amount: z.coerce.number() }))(request, response, next);

    expect((request as Request & { validatedBody?: { amount: number } }).validatedBody).toEqual({
      amount: 12,
    });
    expect(next).toHaveBeenCalledOnce();
    expect(response.status).not.toHaveBeenCalled();
  });

  it("returns structured 400 validation errors for an invalid body", () => {
    const request = { body: { name: 123 } } as unknown as Request;
    const response = makeResponse();
    const next = vi.fn() as unknown as NextFunction;

    validateBody(z.object({ name: z.string() }))(request, response, next);

    expect(response.status).toHaveBeenCalledWith(400);
    expect(response.json).toHaveBeenCalledWith({
      error: "Validation failed",
      details: [
        expect.objectContaining({
          field: "name",
          message: expect.any(String),
          code: "invalid_type",
        }),
      ],
    });
    expect(next).not.toHaveBeenCalled();
  });

  it("passes parsed query data to next and reports invalid query fields", () => {
    const request = { query: { page: "3" } } as unknown as Request;
    const response = makeResponse();
    const next = vi.fn() as unknown as NextFunction;

    validateQuery(z.object({ page: z.coerce.number().int() }))(request, response, next);

    expect((request as Request & { validatedQuery?: { page: number } }).validatedQuery).toEqual({
      page: 3,
    });
    expect(next).toHaveBeenCalledOnce();

    const invalidRequest = { query: { page: "not-a-number" } } as unknown as Request;
    const invalidResponse = makeResponse();
    const invalidNext = vi.fn() as unknown as NextFunction;
    validateQuery(z.object({ page: z.coerce.number() }))(
      invalidRequest,
      invalidResponse,
      invalidNext,
    );

    expect(invalidResponse.status).toHaveBeenCalledWith(400);
    expect(invalidResponse.json).toHaveBeenCalledWith(
      expect.objectContaining({
        error: "Validation failed",
        details: expect.arrayContaining([expect.objectContaining({ field: "page" })]),
      }),
    );
    expect(invalidNext).not.toHaveBeenCalled();
  });

  it("passes parsed route params to next and returns 400 for invalid params", () => {
    const request = { params: { grantId: "42" } } as unknown as Request;
    const response = makeResponse();
    const next = vi.fn() as unknown as NextFunction;

    validateParams(z.object({ grantId: z.coerce.number().int() }))(request, response, next);

    expect((request as Request & { validatedParams?: { grantId: number } }).validatedParams).toEqual(
      { grantId: 42 },
    );
    expect(next).toHaveBeenCalledOnce();

    const invalidRequest = { params: { grantId: "invalid" } } as unknown as Request;
    const invalidResponse = makeResponse();
    const invalidNext = vi.fn() as unknown as NextFunction;
    validateParams(z.object({ grantId: z.coerce.number() }))(
      invalidRequest,
      invalidResponse,
      invalidNext,
    );

    expect(invalidResponse.status).toHaveBeenCalledWith(400);
    expect(invalidResponse.json).toHaveBeenCalledWith(
      expect.objectContaining({
        error: "Validation failed",
        details: expect.arrayContaining([expect.objectContaining({ field: "grantId" })]),
      }),
    );
    expect(invalidNext).not.toHaveBeenCalled();
  });

  it("validates all request sections and attaches parsed values", () => {
    const request = {
      body: { amount: "12" },
      query: { page: "2" },
      params: { grantId: "9" },
    } as unknown as Request;
    const response = makeResponse();
    const next = vi.fn() as unknown as NextFunction;

    validateRequest({
      body: z.object({ amount: z.coerce.number() }),
      query: z.object({ page: z.coerce.number() }),
      params: z.object({ grantId: z.coerce.number() }),
    })(request, response, next);

    expect(request).toMatchObject({
      validatedBody: { amount: 12 },
      validatedQuery: { page: 2 },
      validatedParams: { grantId: 9 },
    });
    expect(next).toHaveBeenCalledOnce();
  });

  it("stops at the first invalid request section with a structured 400", () => {
    const request = {
      body: { amount: "12" },
      query: { page: "invalid" },
      params: { grantId: "9" },
    } as unknown as Request;
    const response = makeResponse();
    const next = vi.fn() as unknown as NextFunction;

    validateRequest({
      body: z.object({ amount: z.coerce.number() }),
      query: z.object({ page: z.coerce.number() }),
      params: z.object({ grantId: z.coerce.number() }),
    })(request, response, next);

    expect(response.status).toHaveBeenCalledWith(400);
    expect(response.json).toHaveBeenCalledWith(
      expect.objectContaining({
        error: "Validation failed",
        details: expect.arrayContaining([expect.objectContaining({ field: "page" })]),
      }),
    );
    expect(next).not.toHaveBeenCalled();
    expect((request as Request & { validatedBody?: { amount: number } }).validatedBody).toEqual({
      amount: 12,
    });
    expect((request as Request & { validatedParams?: { grantId: number } }).validatedParams).toBeUndefined();
  });
});