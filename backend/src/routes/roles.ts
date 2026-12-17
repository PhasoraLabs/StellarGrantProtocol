import { Router } from "express";
import { Repository } from "typeorm";
import { z } from "zod";
import { User } from "../entities/User";
import { Role, RoleName } from "../entities/Role";
import { UserRole } from "../entities/UserRole";
import { RbacService } from "../services/rbac-service";
import { validateBody, validateParams } from "../middlewares/validation-middleware";
import { createRbacMiddleware, AuthenticatedRequest } from "../middlewares/rbac-middleware";
import { addressParamSchema } from "../schemas";

const assignRoleSchema = z.object({
  roleName: z.enum(["user", "grantee", "reviewer", "admin"]),
});

export const buildRolesRouter = (
  userRepo: Repository<User>,
  roleRepo: Repository<Role>,
  userRoleRepo: Repository<UserRole>,
  rbacService: RbacService,
) => {
  const router = Router();
  const { requirePermission } = createRbacMiddleware(rbacService);

  /**
   * @openapi
   * components:
   *   schemas:
   *     Role:
   *       type: object
   *       properties:
   *         id: { type: integer }
   *         name:
   *           type: string
   *           enum: [user, grantee, reviewer, admin]
   *         description: { type: string, nullable: true }
   *         permissions:
   *           type: array
   *           items: { type: string }
   *         createdAt: { type: string, format: date-time }
   *         updatedAt: { type: string, format: date-time }
   *     UserRole:
   *       type: object
   *       properties:
   *         id: { type: integer }
   *         userId: { type: integer }
   *         roleId: { type: integer }
   *         assignedBy: { type: string, nullable: true }
   *         createdAt: { type: string, format: date-time }
   *     RoleAssignmentRequest:
   *       type: object
   *       required: [roleName]
   *       properties:
   *         roleName:
   *           type: string
   *           enum: [user, grantee, reviewer, admin]
   * /roles:
   *   get:
   *     tags:
   *       - Roles
   *     summary: List all roles
   *     description: Returns all RBAC roles defined in the database ordered alphabetically by name.
   *     responses:
   *       200:
   *         description: List of RBAC roles
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   type: array
   *                   items:
   *                     $ref: '#/components/schemas/Role'
   *       500:
   *         description: Failed to retrieve roles
   */
  router.get("/", async (_req, res, next) => {
    try {
      const roles = await roleRepo.find({ order: { name: "ASC" } });
      res.json({ data: roles });
    } catch (error) {
      next(error);
    }
  });

  /**
   * @openapi
   * /roles/permissions:
   *   get:
   *     tags:
   *       - Roles
   *     summary: List all RBAC permissions
   *     description: Returns the complete map of supported RBAC permission keys and their descriptions.
   *     responses:
   *       200:
   *         description: Map of permission keys to human-readable descriptions
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   type: object
   *                   additionalProperties: { type: string }
   *       500:
   *         description: Failed to retrieve permissions
   */
  router.get("/permissions", async (_req, res, next) => {
    try {
      const { PERMISSIONS } = await import("../config/rbac");
      res.json({ data: PERMISSIONS });
    } catch (error) {
      next(error);
    }
  });

  /**
   * @openapi
   * /roles/user/{address}:
   *   get:
   *     tags:
   *       - Roles
   *     summary: Get roles for a user
   *     description: Returns all RBAC roles currently assigned to the given Stellar address.
   *     parameters:
   *       - in: path
   *         name: address
   *         required: true
   *         schema: { type: string, minLength: 10, maxLength: 120 }
   *     responses:
   *       200:
   *         description: Roles assigned to the user
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   type: array
   *                   items:
   *                     $ref: '#/components/schemas/Role'
   *       400:
   *         description: Invalid Stellar address parameter
   *       500:
   *         description: Failed to retrieve user roles
   */
  router.get("/user/:address", validateParams(addressParamSchema), async (req, res, next) => {
    try {
      const { address } = (req as any).validatedParams;
      const roles = await rbacService.getUserRolesByAddress(address);
      res.json({ data: roles });
    } catch (error) {
      next(error);
    }
  });

  /**
   * @openapi
   * /roles/user/{address}/permissions:
   *   get:
   *     tags:
   *       - Roles
   *     summary: Get permissions for a user
   *     description: Returns the aggregated list of effective RBAC permissions granted to the given Stellar address.
   *     parameters:
   *       - in: path
   *         name: address
   *         required: true
   *         schema: { type: string, minLength: 10, maxLength: 120 }
   *     responses:
   *       200:
   *         description: Effective user permissions
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   type: array
   *                   items: { type: string }
   *       400:
   *         description: Invalid Stellar address parameter
   *       500:
   *         description: Failed to retrieve user permissions
   */
  router.get("/user/:address/permissions", validateParams(addressParamSchema), async (req, res, next) => {
    try {
      const { address } = (req as any).validatedParams;
      const permissions = await rbacService.getUserPermissionsByAddress(address);
      res.json({ data: permissions });
    } catch (error) {
      next(error);
    }
  });

  /**
   * @openapi
   * /roles/user/{address}/assign:
   *   post:
   *     tags:
   *       - Roles
   *     summary: Assign a role to a user
   *     description: Assigns an RBAC role to the specified Stellar address. Requires the `users:assign_roles` permission.
   *     parameters:
   *       - in: path
   *         name: address
   *         required: true
   *         schema: { type: string, minLength: 10, maxLength: 120 }
   *     requestBody:
   *       required: true
   *       content:
   *         application/json:
   *           schema:
   *             $ref: '#/components/schemas/RoleAssignmentRequest'
   *     responses:
   *       201:
   *         description: Role assigned to user
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   $ref: '#/components/schemas/UserRole'
   *       400:
   *         description: Invalid Stellar address or roleName
   *       401:
   *         description: Authentication required
   *       403:
   *         description: Forbidden — requires users:assign_roles permission
   *       404:
   *         description: User or role not found
   *       409:
   *         description: User already has this role
   *       500:
   *         description: Failed to assign role
   */
  router.post(
    "/user/:address/assign",
    requirePermission("users:assign_roles" as any),
    validateParams(addressParamSchema),
    validateBody(assignRoleSchema),
    async (req: AuthenticatedRequest, res, next) => {
      try {
        const { address } = (req as any).validatedParams;
        const { roleName } = (req as any).validatedBody;
        const assignedBy = req.user?.stellarAddress || (req as any).adminAddress;

        const userRole = await rbacService.assignRoleByAddress(
          address,
          roleName as RoleName,
          assignedBy,
        );

        res.status(201).json({ data: userRole });
      } catch (error: any) {
        if (error.message === "User not found") {
          res.status(404).json({ error: "User not found" });
          return;
        }
        if (error.message === "Role not found") {
          res.status(404).json({ error: "Role not found" });
          return;
        }
        if (error.message === "User already has this role") {
          res.status(409).json({ error: "User already has this role" });
          return;
        }
        next(error);
      }
    }
  );

  /**
   * @openapi
   * /roles/user/{address}/revoke:
   *   delete:
   *     tags:
   *       - Roles
   *     summary: Revoke a role from a user
   *     description: Revokes an RBAC role from the specified Stellar address. Requires the `users:assign_roles` permission.
   *     parameters:
   *       - in: path
   *         name: address
   *         required: true
   *         schema: { type: string, minLength: 10, maxLength: 120 }
   *     requestBody:
   *       required: true
   *       content:
   *         application/json:
   *           schema:
   *             $ref: '#/components/schemas/RoleAssignmentRequest'
   *     responses:
   *       200:
   *         description: Role revoked from user
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 success: { type: boolean, example: true }
   *       400:
   *         description: Invalid Stellar address or roleName
   *       401:
   *         description: Authentication required
   *       403:
   *         description: Forbidden — requires users:assign_roles permission
   *       404:
   *         description: User or role not found
   *       500:
   *         description: Failed to revoke role
   */
  router.delete(
    "/user/:address/revoke",
    requirePermission("users:assign_roles" as any),
    validateParams(addressParamSchema),
    validateBody(assignRoleSchema),
    async (req: AuthenticatedRequest, res, next) => {
      try {
        const { address } = (req as any).validatedParams;
        const { roleName } = (req as any).validatedBody;

        await rbacService.revokeRoleByAddress(address, roleName as RoleName);

        res.json({ success: true });
      } catch (error: any) {
        if (error.message === "User not found") {
          res.status(404).json({ error: "User not found" });
          return;
        }
        if (error.message === "Role not found") {
          res.status(404).json({ error: "Role not found" });
          return;
        }
        next(error);
      }
    }
  );

  /**
   * @openapi
   * /roles/initialize:
   *   post:
   *     tags:
   *       - Roles
   *     summary: Initialize default RBAC roles
   *     description: Seeds default RBAC roles (`user`, `grantee`, `reviewer`, `admin`) in the database. Requires the `admin:all` permission.
   *     responses:
   *       200:
   *         description: Default roles initialized
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 success: { type: boolean, example: true }
   *                 message: { type: string, example: "Default roles initialized" }
   *       401:
   *         description: Authentication required
   *       403:
   *         description: Forbidden — requires admin:all permission
   *       500:
   *         description: Failed to initialize default roles
   */
  router.post(
    "/initialize",
    requirePermission("admin:all" as any),
    async (_req, res, next) => {
      try {
        await rbacService.initializeDefaultRoles();
        res.json({ success: true, message: "Default roles initialized" });
      } catch (error) {
        next(error);
      }
    }
  );

  return router;
};
