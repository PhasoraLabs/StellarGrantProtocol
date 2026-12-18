import { Router } from "express";
import { Repository } from "typeorm";
import { z } from "zod";
import { Contributor } from "../entities/Contributor";
import { buildAuthMiddleware } from "../middlewares/auth-middleware";
import { SignatureService } from "../services/signature-service";
import { NonceService } from "../services/nonce-service";
import type { AuthenticatedRequest } from "../types/auth";
import type { Request as ExpressRequest } from "express";
import { Notification } from "../entities/Notification";

const prefsSchema = z.object({
  address: z.string().min(10).max(120),
  email: z.string().email().max(254).optional(),
  emailNotifications: z.boolean(),
});

export const buildNotificationsRouter = (
  contributorRepo: Repository<Contributor>,
  signatureService: SignatureService,
  nonceService: NonceService,
  notificationRepo?: Repository<Notification>,
) => {
  const router = Router();
  const authMiddleware = buildAuthMiddleware(signatureService, nonceService);

  /**
   * @openapi
   * components:
   *   schemas:
   *     NotificationPreferences:
   *       type: object
   *       properties:
   *         address: { type: string }
   *         emailNotifications: { type: boolean }
   *         email: { type: string, format: email, nullable: true }
   *     UpdateNotificationPreferencesRequest:
   *       type: object
   *       required: [address, emailNotifications]
   *       properties:
   *         address: { type: string, minLength: 10, maxLength: 120 }
   *         email: { type: string, format: email, maxLength: 254 }
   *         emailNotifications: { type: boolean }
   * /notifications/read-all:
   *   post:
   *     tags:
   *       - Notifications
   *     summary: Mark all notifications as read
   *     description: Marks all unread notifications belonging to the authenticated Stellar address as read.
   *     parameters:
   *       - in: header
   *         name: x-stellar-address
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-signature
   *         required: true
   *         schema: { type: string, format: byte }
   *       - in: header
   *         name: x-stellar-nonce
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-timestamp
   *         required: true
   *         schema: { type: integer }
   *         description: Unix timestamp in milliseconds.
   *     responses:
   *       200:
   *         description: Unread notifications marked as read
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   type: object
   *                   properties:
   *                     updated: { type: integer }
   *       401:
   *         description: Missing or invalid signed authentication
   *       503:
   *         description: Notifications are unavailable
   *       500:
   *         description: Failed to mark notifications as read
   */
  router.post("/read-all", authMiddleware, async (req: any, res, next) => {
    try {
      if (!notificationRepo) {
        res.status(503).json({ error: "Notifications are unavailable" });
        return;
      }
      const result = await notificationRepo
        .createQueryBuilder()
        .update(Notification)
        .set({ readAt: new Date() })
        .where("address = :address", { address: req.user.stellarAddress })
        .andWhere("readAt IS NULL")
        .execute();
      res.json({ data: { updated: result.affected ?? 0 } });
    } catch (error) {
      next(error);
    }
  });

  /**
   * @openapi
   * /notifications/preferences:
   *   put:
   *     tags:
   *       - Notifications
   *     summary: Update notification preferences
   *     description: >
   *       Opt-in or opt-out of email notifications for a given Stellar address.
   *       The authenticated wallet address must match the target `address` in
   *       the request body.
   *     parameters:
   *       - in: header
   *         name: x-stellar-address
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-signature
   *         required: true
   *         schema: { type: string, format: byte }
   *       - in: header
   *         name: x-stellar-nonce
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-timestamp
   *         required: true
   *         schema: { type: integer }
   *     requestBody:
   *       required: true
   *       content:
   *         application/json:
   *           schema:
   *             $ref: '#/components/schemas/UpdateNotificationPreferencesRequest'
   *     responses:
   *       200:
   *         description: Updated notification preferences
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   $ref: '#/components/schemas/NotificationPreferences'
   *       400:
   *         description: Invalid payload
   *       401:
   *         description: Missing or invalid signed authentication
   *       403:
   *         description: Not authorized to update preferences for this address
   *       500:
   *         description: Failed to update notification preferences
   */
  router.put("/preferences", authMiddleware, async (req: any, res, next) => {
    try {
      const parsed = prefsSchema.safeParse(req.body);
      if (!parsed.success) {
        res.status(400).json({ error: "Invalid payload", details: parsed.error.issues });
        return;
      }

      const { address, email, emailNotifications } = parsed.data;

      // Auth: only the address owner can update preferences
      if (req.user.stellarAddress !== address) {
        res.status(403).json({ error: "Not authorized to update preferences for this address" });
        return;
      }

      let contributor = await contributorRepo.findOne({ where: { address } });
      if (!contributor) {
        contributor = contributorRepo.create({ address });
      }

      contributor.emailNotifications = emailNotifications;
      if (email !== undefined) {
        contributor.email = email;
      }

      await contributorRepo.save(contributor);
      res.json({ data: { address, emailNotifications, email: contributor.email } });
    } catch (error) {
      next(error);
    }
  });

  /**
   * @openapi
   * /notifications/preferences/{address}:
   *   get:
   *     tags:
   *       - Notifications
   *     summary: Get notification preferences
   *     description: >
   *       Returns the current email notification preferences for the specified
   *       Stellar address. Requires authentication as the address owner.
   *     parameters:
   *       - in: path
   *         name: address
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-address
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-signature
   *         required: true
   *         schema: { type: string, format: byte }
   *       - in: header
   *         name: x-stellar-nonce
   *         required: true
   *         schema: { type: string }
   *       - in: header
   *         name: x-stellar-timestamp
   *         required: true
   *         schema: { type: integer }
   *     responses:
   *       200:
   *         description: Current notification preferences
   *         content:
   *           application/json:
   *             schema:
   *               type: object
   *               properties:
   *                 data:
   *                   $ref: '#/components/schemas/NotificationPreferences'
   *       401:
   *         description: Missing or invalid signed authentication
   *       403:
   *         description: Not authorized to read preferences for this address
   *       500:
   *         description: Failed to retrieve notification preferences
   */
  router.get("/preferences/:address", authMiddleware, async (req: any, res, next) => {
    try {
      const { address } = req.params;

      // Auth: only the address owner can read preferences
      if (req.user.stellarAddress !== address) {
        res.status(403).json({ error: "Not authorized to read preferences for this address" });
        return;
      }

      const contributor = await contributorRepo.findOne({ where: { address } });

      res.json({
        data: {
          address,
          emailNotifications: contributor?.emailNotifications ?? true,
          email: contributor?.email ?? null,
        },
      });
    } catch (error) {
      next(error);
    }
  });

  return router;
};
