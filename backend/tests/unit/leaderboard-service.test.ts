import { beforeEach, describe, expect, it, vi } from "vitest";
import { Contributor } from "../../src/entities/Contributor";
import { LeaderboardService } from "../../src/services/leaderboard-service";

/** Chainable query builder mock that resolves to the given results. */
function queryBuilder(results: { many?: unknown[]; rawOne?: unknown; rawMany?: unknown[] } = {}) {
  const qb: Record<string, ReturnType<typeof vi.fn>> = {};
  for (const method of [
    "innerJoin", "select", "addSelect", "where", "andWhere", "groupBy", "having",
    "orderBy", "addOrderBy", "offset", "limit", "take",
  ]) {
    qb[method] = vi.fn(() => qb);
  }
  qb.getMany = vi.fn(async () => results.many ?? []);
  qb.getRawOne = vi.fn(async () => results.rawOne);
  qb.getRawMany = vi.fn(async () => results.rawMany ?? []);
  return qb;
}

const contributor = (address: string, reputation: number, totalGrantsCompleted = 0) => ({
  address, reputation, totalGrantsCompleted, isBlacklisted: false, email: "private@example.com",
});

describe("LeaderboardService (#1578)", () => {
  let contributorRepo: Record<string, ReturnType<typeof vi.fn>>;
  let logRepo: Record<string, ReturnType<typeof vi.fn>>;
  let service: LeaderboardService;

  beforeEach(() => {
    contributorRepo = {
      findAndCount: vi.fn(async () => [[], 0]),
      findOne: vi.fn(async () => null),
      count: vi.fn(async () => 0),
      createQueryBuilder: vi.fn(),
    };
    logRepo = { createQueryBuilder: vi.fn() };
    service = new LeaderboardService({
      getRepository: (entity: unknown) => (entity === Contributor ? contributorRepo : logRepo),
    } as any);
  });

  const queueLogQueries = (...qbs: unknown[]) =>
    qbs.forEach((qb) => logRepo.createQueryBuilder.mockReturnValueOnce(qb));

  describe("all-time", () => {
    it("excludes blacklisted users, sorts by reputation and breaks ties by address", async () => {
      contributorRepo.findAndCount.mockResolvedValue([[contributor("GA", 50, 3), contributor("GB", 50)], 2]);

      const [entries, total] = await service.getLeaderboard("all-time");

      expect(contributorRepo.findAndCount).toHaveBeenCalledWith({
        where: { isBlacklisted: false },
        order: { reputation: "DESC", address: "ASC" },
        skip: 0,
        take: 20,
      });
      expect(total).toBe(2);
      expect(entries).toEqual([
        { address: "GA", reputation: 50, totalGrantsCompleted: 3 },
        { address: "GB", reputation: 50, totalGrantsCompleted: 0 },
      ]);
    });

    it("translates page and limit into skip and take", async () => {
      await service.getLeaderboard("all-time", 3, 10);
      expect(contributorRepo.findAndCount).toHaveBeenCalledWith(
        expect.objectContaining({ skip: 20, take: 10 }),
      );
    });

    it("continues after the cursor and fetches one extra row", async () => {
      const qb = queryBuilder({ many: [contributor("GC", 40)] });
      contributorRepo.createQueryBuilder.mockReturnValue(qb);
      contributorRepo.findOne.mockResolvedValue(contributor("GB", 50));
      contributorRepo.count.mockResolvedValue(3);

      const [entries, total] = await service.getLeaderboardAfterCursor("all-time", "GB", 5);

      expect(qb.where).toHaveBeenCalledWith("c.isBlacklisted = false");
      expect(contributorRepo.count).toHaveBeenCalledWith({ where: { isBlacklisted: false } });
      expect(qb.orderBy).toHaveBeenCalledWith("c.reputation", "DESC");
      expect(qb.addOrderBy).toHaveBeenCalledWith("c.address", "ASC");
      expect(qb.take).toHaveBeenCalledWith(6);
      expect(qb.andWhere).toHaveBeenCalledWith(
        expect.stringContaining("c.reputation = :rep AND c.address > :addr"),
        { rep: 50, addr: "GB" },
      );
      expect(total).toBe(3);
      expect(entries.map((e) => e.address)).toEqual(["GC"]);
    });

    it("starts from the top when the cursor address is unknown", async () => {
      const qb = queryBuilder();
      contributorRepo.createQueryBuilder.mockReturnValue(qb);
      await service.getLeaderboardAfterCursor("all-time", "GMISSING", 5);
      expect(qb.andWhere).not.toHaveBeenCalled();
    });
  });

  describe("monthly", () => {
    it("ranks by summed gains in the last 30 days, excluding blacklisted users", async () => {
      const count = queryBuilder({ rawOne: { count: "12" } });
      const rows = queryBuilder({
        rawMany: [
          { address: "GA", monthlyReputation: "30" },
          { address: "GB", monthlyReputation: "30" },
        ],
      });
      queueLogQueries(count, rows);
      contributorRepo.findOne.mockResolvedValueOnce(contributor("GA", 999, 4)).mockResolvedValueOnce(null);

      const before = Date.now();
      const [entries, total] = await service.getLeaderboard("monthly", 2, 10);

      for (const qb of [count, rows]) {
        expect(qb.andWhere).toHaveBeenCalledWith("c.isBlacklisted = false");
        const { thirtyDaysAgo } = qb.where.mock.calls[0][1] as { thirtyDaysAgo: Date };
        const ageDays = (before - thirtyDaysAgo.getTime()) / 86_400_000;
        expect(Math.abs(ageDays - 30)).toBeLessThan(0.1); // tolerates a DST shift
      }
      expect(rows.orderBy).toHaveBeenCalledWith("SUM(log.gain)", "DESC");
      expect(rows.addOrderBy).toHaveBeenCalledWith("log.address", "ASC");
      expect(rows.offset).toHaveBeenCalledWith(10);
      expect(rows.limit).toHaveBeenCalledWith(10);
      expect(total).toBe(12);
      expect(entries).toEqual([
        { address: "GA", reputation: 30, totalGrantsCompleted: 4 },
        { address: "GB", reputation: 30, totalGrantsCompleted: 0 },
      ]);
    });

    it.each([[{ count: "0" }], [undefined]])(
      "falls back to the all-time ranking without recent activity (%o)",
      async (rawOne) => {
        queueLogQueries(queryBuilder({ rawOne }));
        contributorRepo.findAndCount.mockResolvedValue([[contributor("GA", 50)], 1]);
        const [entries, total] = await service.getLeaderboard("monthly");
        expect(total).toBe(1);
        expect(entries[0]).toMatchObject({ address: "GA", reputation: 50 });
      },
    );

    it("continues after the cursor using its monthly total", async () => {
      const rows = queryBuilder({ rawMany: [{ address: "GC", monthlyReputation: "10" }] });
      queueLogQueries(
        queryBuilder({ rawOne: { count: "3" } }),
        queryBuilder({ rawOne: { monthlyReputation: "20" } }),
        rows,
      );

      const [entries, total] = await service.getLeaderboardAfterCursor("monthly", "GB", 5);

      expect(rows.andWhere).toHaveBeenCalledWith("c.isBlacklisted = false");
      expect(rows.having).toHaveBeenCalledWith(
        expect.stringContaining("SUM(log.gain) = :rep AND log.address > :addr"),
        { rep: 20, addr: "GB" },
      );
      expect(rows.limit).toHaveBeenCalledWith(6);
      expect(total).toBe(3);
      expect(entries).toEqual([{ address: "GC", reputation: 10, totalGrantsCompleted: 0 }]);
    });
  });
});
