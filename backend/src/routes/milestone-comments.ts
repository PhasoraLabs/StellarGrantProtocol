import { Router, RequestHandler } from "express";
import { Repository } from "typeorm";
import { z } from "zod";
import { Milestone } from "../entities/Milestone";
import { MilestoneComment } from "../entities/MilestoneComment";
import { GrantReviewer } from "../entities/GrantReviewer";
import { notificationService } from "../services/notification-service";
import { env } from "../config/env";
import {
  validateParams,
  validateRequest,
} from "../middlewares/validation-middleware";
import { milestoneCommentCreateSchema, idParamSchema } from "../schemas";
import { sanitizeComment } from "../utils/sanitize";

export const buildMilestoneCommentsRouter = (
  milestoneRepo: Repository<Milestone>,
  commentsRepo: Repository<MilestoneComment>,
  reviewerRepo: Repository<GrantReviewer>,
  adminMiddleware: RequestHandler,
) => {
  const router = Router();

  /**
   * @openapi
   * /milestones/{id}/comments:
   *   get:
   *     summary: List milestone comments
   *     description: >
   *       Returns all comments for a milestone ordered by `createdAt ASC, id ASC`.
   *       No authentication required.
   *     parameters:
   *       - in: path
   *         name: id
   *         required: true
   *         schema:
   *           type: integer
   *         description: Milestone ID
   *     responses:
   *       200:
   *         description: Array of comment objects
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   type: array
   *                   items:
   *                     $ref: '#/components/schemas/MilestoneComment'
   *       404:
   *         description: Milestone not found
   */
  router.get(
    "/milestones/:id/comments",
    validateParams(idParamSchema),
    async (req, res, next) => {
      try {
        const { id } = (req as any).validatedParams;

        const milestone = await milestoneRepo.findOne({ where: { id } });
        if (!milestone) {
          res.status(404).json({ error: "Milestone not found" });
          return;
        }

        const comments = await commentsRepo.find({
          where: { milestoneId: id },
          order: { createdAt: "ASC", id: "ASC" },
        });

        res.json({ data: comments });
      } catch (error) {
        next(error);
      }
    },
  );

  /**
   * @openapi
   * /milestones/{id}/comments:
   *   post:
   *     summary: Post a comment on a milestone
   *     description: >
   *       Creates a new comment on a milestone. `content` is HTML-escaped before
   *       storage — script tags and HTML markup are neutralised. Optionally
   *       supply `parentCommentId` to thread a reply under an existing comment
   *       that belongs to the same milestone. After creation, a
   *       `milestone_comment_added` notification is sent to the grant recipient
   *       and all assigned reviewers (excluding the comment author).
   *     parameters:
   *       - in: path
   *         name: id
   *         required: true
   *         schema:
   *           type: integer
   *         description: Milestone ID
   *     requestBody:
   *       required: true
   *       content:
   *         application/json:
   *           schema:
   *             type: object
   *             required: [content, authorAddress]
   *             properties:
   *               content:
   *                 type: string
   *                 minLength: 1
   *                 maxLength: 4000
   *               authorAddress:
   *                 type: string
   *                 description: Stellar address of the comment author.
   *               parentCommentId:
   *                 type: integer
   *                 nullable: true
   *                 description: >
   *                   ID of an existing comment in the same milestone to reply to.
   *     responses:
   *       201:
   *         description: Comment created
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   $ref: '#/components/schemas/MilestoneComment'
   *       400:
   *         description: Validation error or invalid parentCommentId
   *       404:
   *         description: Milestone not found
   */
  router.post(
    "/milestones/:id/comments",
    validateRequest({
      params: idParamSchema,
      body: milestoneCommentCreateSchema,
    }),
    async (req, res, next) => {
      try {
        const { id } = (req as any).validatedParams;
        const payload = (req as any).validatedBody;

        const milestone = await milestoneRepo.findOne({
          where: { id },
          relations: { grant: true },
        });
        if (!milestone) {
          res.status(404).json({ error: "Milestone not found" });
          return;
        }

        if (payload.parentCommentId) {
          const parent = await commentsRepo.findOne({
            where: { id: payload.parentCommentId },
          });
          if (!parent || parent.milestoneId !== id) {
            res.status(400).json({ error: "Invalid parentCommentId" });
            return;
          }
        }

        const saved = await commentsRepo.save({
          milestoneId: id,
          content: sanitizeComment(payload.content),
          authorAddress: payload.authorAddress,
          parentCommentId: payload.parentCommentId ?? null,
        });

        const reviewers = await reviewerRepo.find({
          where: { grantId: milestone.grantId },
        });
        const recipients = new Set<string>([
          milestone.grant.recipient,
          ...reviewers.map((reviewer) => reviewer.reviewerStellarAddress),
        ]);
        recipients.delete(payload.authorAddress);

        for (const address of recipients) {
          notificationService.notifyUser(address, "milestone_comment_added", {
            commentId: saved.id,
            milestoneId: id,
            grantId: milestone.grantId,
            authorAddress: payload.authorAddress,
          });
        }

        res.status(201).json({ data: saved });
      } catch (error) {
        next(error);
      }
    },
  );

  /**
   * @openapi
   * /milestones/{id}/comments/{commentId}:
   *   delete:
   *     summary: Delete a milestone comment (admin only)
   *     description: >
   *       Hard-deletes a comment. Restricted to platform admins — the caller
   *       must supply their admin Stellar address in the `x-admin-address`
   *       request header.
   *     parameters:
   *       - in: path
   *         name: id
   *         required: true
   *         schema:
   *           type: integer
   *         description: Milestone ID
   *       - in: path
   *         name: commentId
   *         required: true
   *         schema:
   *           type: integer
   *         description: Comment ID
   *       - in: header
   *         name: x-admin-address
   *         required: true
   *         schema:
   *           type: string
   *         description: Stellar address of a platform admin.
   *     responses:
   *       200:
   *         description: Comment deleted
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 ok:
   *                   type: boolean
   *                   example: true
   *       403:
   *         description: Admin privileges required
   *       404:
   *         description: Comment not found
   */
  router.delete(
    "/milestones/:id/comments/:commentId",
    validateRequest({
      params: z.object({
        id: z.coerce.number().int().positive(),
        commentId: z.coerce.number().int().positive(),
      }),
    }),
    async (req, res, next) => {
      try {
        const { id, commentId } = (req as any).validatedParams;

        const actor = req.header("x-admin-address");
        if (!actor) {
          res.status(401).json({ error: "Missing x-admin-address header" });
          return;
        }
        if (!env.adminAddresses.includes(actor)) {
          res.status(403).json({ error: "Admin privileges required" });
          return;
        }

        const comment = await commentsRepo.findOne({
          where: { id: commentId, milestoneId: id },
        });
        if (!comment) {
          res.status(404).json({ error: "Comment not found" });
          return;
        }

        await commentsRepo.delete({ id: comment.id });
        res.json({ ok: true });
      } catch (error) {
        next(error);
      }
    },
  );

  return router;
};
