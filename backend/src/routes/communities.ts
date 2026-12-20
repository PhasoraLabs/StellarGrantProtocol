import { Router } from "express";
import { Repository } from "typeorm";
import { z } from "zod";
import { Community } from "../entities/Community";
import { Grant } from "../entities/Grant";
import { env } from "../config/env";
import { Activity } from "../entities/Activity";
import {
  validateBody,
  validateParams,
  validateQuery,
  validateRequest,
} from "../middlewares/validation-middleware";
import {
  communityCreateSchema,
  communityUpdateSchema,
  idParamSchema,
  paginationSchema,
} from "../schemas";
import {
  createRbacMiddleware,
  AuthenticatedRequest,
} from "../middlewares/rbac-middleware";
import { RbacService } from "../services/rbac-service";
import { Permission } from "../config/rbac";
import { WebhookDispatcher } from "../services/webhook-dispatcher";
import { WebhookEventType } from "../entities/WebhookSubscription";
import {
  DEFAULT_LIMIT,
  MAX_LIMIT,
  MAX_PAGE,
  MIN_LIMIT,
  calculatePaginationMeta,
  getPaginationOffset,
  normalizePagination,
} from "../utils/pagination";

const communityListQuerySchema = z.object({
  page: z.coerce.number().int().min(1).max(MAX_PAGE).default(1),
  limit: z.coerce
    .number()
    .int()
    .min(MIN_LIMIT)
    .max(MAX_LIMIT)
    .default(DEFAULT_LIMIT),
});

type CommunityListQuery = z.infer<typeof communityListQuerySchema>;

/**
 * Public community reads are identical for every caller, so let browsers and
 * shared caches reuse them briefly and serve stale while revalidating (#1613).
 */
export const PUBLIC_COMMUNITY_CACHE_CONTROL =
  "public, max-age=60, stale-while-revalidate=300";

const isPlatformAdmin = (address?: string) =>
  !!address && env.adminAddresses.includes(address);

export const buildCommunitiesRouter = (
  communityRepo: Repository<Community>,
  grantRepo: Repository<Grant>,
  activityRepo: Repository<Activity>,
  rbacService: RbacService,
  webhookDispatcher?: WebhookDispatcher,
) => {
  const router = Router();
  const { requirePermission, requireAnyPermission } =
    createRbacMiddleware(rbacService);

  /**
   * @openapi
   * /communities:
   *   get:
   *     summary: List all communities
   *     description: >
   *       Returns every community ordered by `featured DESC, name ASC`.
   *       No authentication required.
   *     responses:
   *       200:
   *         description: Array of community objects
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   type: array
   *                   items:
   *                     $ref: '#/components/schemas/Community'
   */
  router.get(
    "/",
    validateQuery(communityListQuerySchema),
    async (req, res, next) => {
      try {
        const query = (req as typeof req & { validatedQuery: CommunityListQuery })
          .validatedQuery;
        const { page, limit } = normalizePagination(query.page, query.limit);

        const [communities, total] = await communityRepo.findAndCount({
          order: { featured: "DESC", name: "ASC" },
          skip: getPaginationOffset(page, limit),
          take: limit,
        });

        res.set("Cache-Control", PUBLIC_COMMUNITY_CACHE_CONTROL);
        res.json({
          data: communities,
          meta: calculatePaginationMeta(total, page, limit),
        });
      } catch (error) {
        next(error);
      }
    },
  );

  /**
   * @openapi
   * /communities:
   *   post:
   *     summary: Create a community
   *     description: >
   *       Creates a new community. Requires the `communities:create` permission.
   *       The caller's Stellar address (from the verified session) is used as
   *       the default admin if `adminAddresses` is not supplied.
   *     security:
   *       - stellarSignature: []
   *     requestBody:
   *       required: true
   *       content:
   *         application/json:
   *           schema:
   *             type: object
   *             required: [name]
   *             properties:
   *               name:
   *                 type: string
   *                 description: Unique community name.
   *               description:
   *                 type: string
   *                 nullable: true
   *               logoUrl:
   *                 type: string
   *                 format: uri
   *                 nullable: true
   *               adminAddresses:
   *                 type: array
   *                 items:
   *                   type: string
   *                 description: Stellar addresses that can manage this community.
   *               featured:
   *                 type: boolean
   *                 default: false
   *     responses:
   *       201:
   *         description: Community created
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   $ref: '#/components/schemas/Community'
   *       401:
   *         description: Authentication required
   *       403:
   *         description: Insufficient permissions
   *       409:
   *         description: Community name already exists
   */
  router.post(
    "/",
    requirePermission("communities:create" as Permission),
    validateBody(communityCreateSchema),
    async (req: AuthenticatedRequest, res, next) => {
      try {
        const payload = (req as any).validatedBody;
        // Only use verified session identity - remove header fallback
        const stellarAddress = req.user?.stellarAddress;

        if (!stellarAddress) {
          res.status(401).json({ error: "Authentication required" });
          return;
        }

        const created = await communityRepo.save({
          name: payload.name.trim(),
          description: payload.description?.trim() ?? null,
          logoUrl: payload.logoUrl ?? null,
          adminAddresses: payload.adminAddresses?.map((address: string) =>
            address.trim(),
          ) ?? [stellarAddress],
          featured: payload.featured ?? false,
        });

        webhookDispatcher?.dispatch(WebhookEventType.COMMUNITY_CREATED, {
          communityId: created.id,
          name: created.name,
          adminAddresses: created.adminAddresses,
        });

        res.status(201).json({ data: created });
      } catch (error: any) {
        if (error?.code === "23505" || error?.code === "SQLITE_CONSTRAINT") {
          res.status(409).json({ error: "Community name already exists" });
          return;
        }
        next(error);
      }
    },
  );

  /**
   * @openapi
   * /communities/{id}:
   *   patch:
   *     summary: Update a community
   *     description: >
   *       Updates `description`, `logoUrl`, or `featured` on an existing
   *       community. Requires either the `communities:update` or `admin:all`
   *       permission **and** the caller must be a platform admin or a community
   *       admin address.
   *     security:
   *       - stellarSignature: []
   *     parameters:
   *       - in: path
   *         name: id
   *         required: true
   *         schema:
   *           type: integer
   *         description: Community ID
   *     requestBody:
   *       required: true
   *       content:
   *         application/json:
   *           schema:
   *             type: object
   *             properties:
   *               description:
   *                 type: string
   *               logoUrl:
   *                 type: string
   *                 format: uri
   *                 nullable: true
   *               featured:
   *                 type: boolean
   *     responses:
   *       200:
   *         description: Updated community
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   $ref: '#/components/schemas/Community'
   *       401:
   *         description: Authentication required
   *       403:
   *         description: Community admin privileges required
   *       404:
   *         description: Community not found
   */
  router.patch(
    "/:id",
    requireAnyPermission(["communities:update", "admin:all"] as Permission[]),
    validateRequest({ params: idParamSchema, body: communityUpdateSchema }),
    async (req: AuthenticatedRequest, res, next) => {
      try {
        const { id } = (req as any).validatedParams;
        // Only use verified session identity - remove header fallback
        const stellarAddress = req.user?.stellarAddress;

        if (!stellarAddress) {
          res.status(401).json({ error: "Authentication required" });
          return;
        }

        const community = await communityRepo.findOne({ where: { id } });
        if (!community) {
          res.status(404).json({ error: "Community not found" });
          return;
        }

        const canManage =
          isPlatformAdmin(stellarAddress) ||
          (community.adminAddresses ?? []).includes(stellarAddress);
        if (!canManage) {
          res
            .status(403)
            .json({ error: "Community admin privileges required" });
          return;
        }

        const payload = (req as any).validatedBody;
        if (payload.description !== undefined) {
          community.description = payload.description.trim();
        }
        if (payload.logoUrl !== undefined) {
          community.logoUrl = payload.logoUrl;
        }
        if (payload.featured !== undefined) {
          community.featured = payload.featured;
        }

        const saved = await communityRepo.save(community);

        webhookDispatcher?.dispatch(WebhookEventType.COMMUNITY_UPDATED, {
          communityId: saved.id,
          name: saved.name,
          featured: saved.featured,
        });

        res.json({ data: saved });
      } catch (error) {
        next(error);
      }
    },
  );

  /**
   * @openapi
   * /communities/{id}/grants:
   *   get:
   *     summary: List grants in a community
   *     description: >
   *       Returns a paginated list of grants belonging to the specified
   *       community, ordered by `updatedAt DESC`. The response also includes
   *       the community record and up to 100 recent activity rows for those
   *       grants.
   *     parameters:
   *       - in: path
   *         name: id
   *         required: true
   *         schema:
   *           type: integer
   *         description: Community ID
   *       - in: query
   *         name: page
   *         schema:
   *           type: integer
   *           minimum: 1
   *           default: 1
   *       - in: query
   *         name: limit
   *         schema:
   *           type: integer
   *           minimum: 1
   *           maximum: 100
   *           default: 20
   *     responses:
   *       200:
   *         description: Paginated grant list with community metadata
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   type: array
   *                   items:
   *                     $ref: '#/components/schemas/Grant'
   *                 community:
   *                   $ref: '#/components/schemas/Community'
   *                 activity:
   *                   type: array
   *                 meta:
   *                   type: object
   *                   properties:
   *                     total:
   *                       type: integer
   *                     page:
   *                       type: integer
   *                     limit:
   *                       type: integer
   *                     totalPages:
   *                       type: integer
   *       404:
   *         description: Community not found
   */
  router.get(
    "/:id/grants",
    validateParams(idParamSchema),
    validateQuery(paginationSchema),
    async (req, res, next) => {
      try {
        const { id } = (req as any).validatedParams;
        const { page, limit } = (req as any).validatedQuery;

        const community = await communityRepo.findOne({ where: { id } });
        if (!community) {
          res.status(404).json({ error: "Community not found" });
          return;
        }

        const [grants, total] = await grantRepo.findAndCount({
          where: { communityId: id },
          order: { updatedAt: "DESC" },
          skip: (page - 1) * limit,
          take: limit,
        });

        const grantIds = grants.map((grant) => grant.id);
        const activity = grantIds.length
          ? await activityRepo.find({
            where: grantIds.map((grantId) => ({
              entityType: "grant",
              entityId: grantId,
            })),
            order: { timestamp: "DESC" },
            take: 100,
          })
          : [];

        res.set("Cache-Control", PUBLIC_COMMUNITY_CACHE_CONTROL);
        res.json({
          data: grants,
          community,
          activity,
          meta: {
            total,
            page,
            limit,
            totalPages: Math.ceil(total / limit),
          },
        });
      } catch (error) {
        next(error);
      }
    },
  );

  /**
   * @openapi
   * /communities/{id}/grants/{grantId}:
   *   post:
   *     summary: Assign a grant to a community
   *     description: >
   *       Associates an existing grant with the specified community by setting
   *       `grant.communityId`. Requires the `communities:manage` permission.
   *     security:
   *       - stellarSignature: []
   *     parameters:
   *       - in: path
   *         name: id
   *         required: true
   *         schema:
   *           type: integer
   *         description: Community ID
   *       - in: path
   *         name: grantId
   *         required: true
   *         schema:
   *           type: integer
   *         description: Grant ID to assign
   *     responses:
   *       200:
   *         description: Grant updated with the new communityId
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   $ref: '#/components/schemas/Grant'
   *       403:
   *         description: Insufficient permissions
   *       404:
   *         description: Community or grant not found
   */
  router.post(
    "/:id/grants/:grantId",
    requirePermission("communities:manage" as Permission),
    validateRequest({
      params: z.object({
        id: z.coerce.number().int().positive(),
        grantId: z.coerce.number().int().positive(),
      }),
    }),
    async (req: AuthenticatedRequest, res, next) => {
      try {
        const { id, grantId } = (req as any).validatedParams;

        const community = await communityRepo.findOne({ where: { id } });
        if (!community) {
          res.status(404).json({ error: "Community not found" });
          return;
        }

        const grant = await grantRepo.findOne({ where: { id: grantId } });
        if (!grant) {
          res.status(404).json({ error: "Grant not found" });
          return;
        }

        grant.communityId = id;
        await grantRepo.save(grant);
        res.json({ data: grant });
      } catch (error) {
        next(error);
      }
    },
  );

  return router;
};
