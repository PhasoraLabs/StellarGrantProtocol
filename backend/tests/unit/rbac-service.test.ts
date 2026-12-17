import { beforeEach, describe, expect, it, vi } from "vitest";
import { Permission, ROLE_PERMISSIONS, getRolePermissions } from "../../src/config/rbac";
import { Role, RoleName } from "../../src/entities/Role";
import { User } from "../../src/entities/User";
import { UserRole } from "../../src/entities/UserRole";
import { RbacService } from "../../src/services/rbac-service";

const role = (name: RoleName, id: number): Role => ({
  id,
  name,
  description: null,
  permissions: getRolePermissions(name),
} as Role);

function setup() {
  const user = { id: 7, stellarAddress: "GBRPYHIL2C2WBO36G6UIGR2PA4M3TQ7VOY3RTMAL4LRRA67ZOHQ65SZD" } as User;
  const roles = [
    role(RoleName.USER, 1),
    role(RoleName.GRANTEE, 2),
    role(RoleName.REVIEWER, 3),
    role(RoleName.ADMIN, 4),
  ];
  const rolesByName = new Map(roles.map((entry) => [entry.name, entry]));
  const rolesById = new Map(roles.map((entry) => [entry.id, entry]));
  const assignments: UserRole[] = [];

  const userRepo = { findOne: vi.fn(async (): Promise<User | null> => user) };
  const roleRepo = {
    findOne: vi.fn(async ({ where }: any) => rolesByName.get(where.name) ?? null),
    create: vi.fn((data: Partial<Role>) => ({ ...data } as Role)),
    save: vi.fn(async (entry: Role) => entry),
  };
  const userRoleRepo = {
    find: vi.fn(async ({ where }: any) =>
      assignments
        .filter((assignment) => assignment.userId === where.userId)
        .map((assignment) => ({ ...assignment, role: rolesById.get(assignment.roleId) })),
    ),
    findOne: vi.fn(async ({ where }: any) =>
      assignments.find(
        (assignment) => assignment.userId === where.userId && assignment.roleId === where.roleId,
      ) ?? null,
    ),
    create: vi.fn((data: Partial<UserRole>) => ({ ...data } as UserRole)),
    save: vi.fn(async (assignment: UserRole) => {
      assignments.push(assignment);
      return assignment;
    }),
    delete: vi.fn(async (criteria: any) => {
      const start = assignments.length;
      for (let index = assignments.length - 1; index >= 0; index -= 1) {
        const assignment = assignments[index];
        if (assignment.userId === criteria.userId && assignment.roleId === criteria.roleId) {
          assignments.splice(index, 1);
        }
      }
      return { affected: start - assignments.length, raw: [] };
    }),
  };

  return {
    user,
    roles,
    rolesById,
    userRepo,
    roleRepo,
    userRoleRepo,
    assignments,
    service: new RbacService(userRepo as any, roleRepo as any, userRoleRepo as any),
  };
}

const assign = (userId: number, roleId: number, assignedBy = "GADMIN"): UserRole =>
  ({ userId, roleId, assignedBy } as UserRole);

describe("RbacService role resolution (#1582)", () => {
  let setupResult: ReturnType<typeof setup>;

  beforeEach(() => {
    setupResult = setup();
  });

  it("returns the roles assigned to a user with their role relation loaded", async () => {
    const { service, userRoleRepo, rolesById, assignments } = setupResult;
    assignments.push(assign(7, 1), assign(7, 3), assign(8, 4));

    await expect(service.getUserRoles(7)).resolves.toEqual([rolesById.get(1), rolesById.get(3)]);
    expect(userRoleRepo.find).toHaveBeenCalledWith({
      where: { userId: 7 },
      relations: ["role"],
    });
  });

  it("returns no roles for an unknown stellar address", async () => {
    const { service, userRepo, userRoleRepo } = setupResult;
    userRepo.findOne.mockResolvedValueOnce(null);

    await expect(service.getUserRolesByAddress("GUNKNOWN")).resolves.toEqual([]);
    expect(userRepo.findOne).toHaveBeenCalledWith({ where: { stellarAddress: "GUNKNOWN" } });
    expect(userRoleRepo.find).not.toHaveBeenCalled();
  });

  it("resolves roles for a known stellar address", async () => {
    const { service, user, userRepo, rolesById, assignments } = setupResult;
    assignments.push(assign(user.id, 2));

    await expect(service.getUserRolesByAddress(user.stellarAddress)).resolves.toEqual([
      rolesById.get(2),
    ]);
    expect(userRepo.findOne).toHaveBeenCalledWith({ where: { stellarAddress: user.stellarAddress } });
  });

  it("unions and deduplicates permissions across roles", async () => {
    const { service, assignments } = setupResult;
    assignments.push(assign(7, 1), assign(7, 2));

    const permissions = await service.getUserPermissions(7);

    expect(permissions).toHaveLength(9);
    expect(new Set(permissions)).toEqual(
      new Set<Permission>([
        ...ROLE_PERMISSIONS[RoleName.USER],
        "grants:create",
        "grants:update",
        "milestones:create",
        "milestones:comment",
      ]),
    );
  });

  it("returns permissions by address, including an empty set for unknown users", async () => {
    const { service, user, userRepo, assignments } = setupResult;
    assignments.push(assign(7, 3));

    await expect(service.getUserPermissionsByAddress(user.stellarAddress)).resolves.toContain(
      "milestones:approve",
    );

    userRepo.findOne.mockResolvedValueOnce(null);
    await expect(service.getUserPermissionsByAddress("GUNKNOWN")).resolves.toEqual([]);
  });
});

describe("RbacService permission checks (#1582)", () => {
  let setupResult: ReturnType<typeof setup>;

  beforeEach(() => {
    setupResult = setup();
  });

  it("grants permissions from any assigned role and denies permissions from none", async () => {
    const { service, assignments } = setupResult;
    assignments.push(assign(7, 1));
    await expect(service.userHasPermission(7, "grants:read")).resolves.toBe(true);
    await expect(service.userHasPermission(7, "grants:create")).resolves.toBe(false);

    assignments.push(assign(7, 2));
    await expect(service.userHasPermission(7, "grants:create")).resolves.toBe(true);
  });

  it("treats the admin role as having every permission", async () => {
    const { service, assignments } = setupResult;
    assignments.push(assign(7, 4));

    await expect(service.userHasPermission(7, "admin:config")).resolves.toBe(true);
    await expect(service.userHasPermission(7, "grants:delete" as Permission)).resolves.toBe(true);
  });

  it("checks permissions by stellar address and denies unknown users", async () => {
    const { service, user, userRepo, assignments } = setupResult;
    assignments.push(assign(7, 3));

    await expect(
      service.userHasPermissionByAddress(user.stellarAddress, "milestones:approve"),
    ).resolves.toBe(true);
    await expect(
      service.userHasPermissionByAddress(user.stellarAddress, "grants:delete"),
    ).resolves.toBe(false);

    userRepo.findOne.mockResolvedValueOnce(null);
    await expect(
      service.userHasPermissionByAddress("GUNKNOWN", "grants:read"),
    ).resolves.toBe(false);
  });

  it("checks any-of permissions by id and by address", async () => {
    const { service, user, assignments } = setupResult;
    assignments.push(assign(7, 1), assign(7, 3));

    await expect(
      service.userHasAnyPermission(7, ["grants:create" as Permission, "milestones:approve"]),
    ).resolves.toBe(true);
    await expect(
      service.userHasAnyPermission(7, ["grants:delete" as Permission, "admin:all"]),
    ).resolves.toBe(false);
    await expect(
      service.userHasAnyPermissionByAddress(user.stellarAddress, ["admin:all", "milestones:reject"]),
    ).resolves.toBe(true);
  });
});

describe("RbacService role assignment and revocation (#1582)", () => {
  it("creates and saves a role assignment with the assigning address", async () => {
    const { service, roleRepo, userRoleRepo } = setup();

    const result = await service.assignRole(7, RoleName.REVIEWER, "GADMIN");

    expect(roleRepo.findOne).toHaveBeenCalledWith({ where: { name: RoleName.REVIEWER } });
    expect(userRoleRepo.findOne).toHaveBeenCalledWith({ where: { userId: 7, roleId: 3 } });
    expect(userRoleRepo.create).toHaveBeenCalledWith({
      userId: 7,
      roleId: 3,
      assignedBy: "GADMIN",
    });
    expect(result).toMatchObject({ userId: 7, roleId: 3, assignedBy: "GADMIN" });
  });

  it("does not persist a duplicate role assignment", async () => {
    const { service, userRoleRepo } = setup();
    await service.assignRole(7, RoleName.USER, "GADMIN");

    await expect(service.assignRole(7, RoleName.USER, "GADMIN")).rejects.toThrow(
      "User already has this role",
    );
    expect(userRoleRepo.create).toHaveBeenCalledTimes(1);
    expect(userRoleRepo.save).toHaveBeenCalledTimes(1);
  });

  it("rejects assignments for unknown users and roles", async () => {
    const { service, userRepo, roleRepo, userRoleRepo } = setup();
    userRepo.findOne.mockResolvedValueOnce(null);
    await expect(service.assignRole(7, RoleName.USER, "GADMIN")).rejects.toThrow("User not found");
    expect(roleRepo.findOne).not.toHaveBeenCalled();

    roleRepo.findOne.mockResolvedValueOnce(null);
    await expect(service.assignRole(7, RoleName.USER, "GADMIN")).rejects.toThrow("Role not found");
    expect(userRoleRepo.findOne).not.toHaveBeenCalled();
  });

  it("assigns and revokes roles by stellar address", async () => {
    const { service, user, userRepo, userRoleRepo } = setup();

    await service.assignRoleByAddress(user.stellarAddress, RoleName.ADMIN, "GADMIN");
    expect(userRepo.findOne).toHaveBeenCalledWith({ where: { stellarAddress: user.stellarAddress } });
    expect(userRoleRepo.save).toHaveBeenCalledWith(expect.objectContaining({ roleId: 4 }));

    await service.revokeRoleByAddress(user.stellarAddress, RoleName.ADMIN);
    expect(userRoleRepo.delete).toHaveBeenCalledWith({ userId: 7, roleId: 4 });
  });

  it("rejects revocation of an unknown role and unknown address", async () => {
    const { service, userRepo, roleRepo, userRoleRepo } = setup();
    roleRepo.findOne.mockResolvedValueOnce(null);
    await expect(service.revokeRole(7, RoleName.USER)).rejects.toThrow("Role not found");
    expect(userRoleRepo.delete).not.toHaveBeenCalled();

    userRepo.findOne.mockResolvedValueOnce(null);
    await expect(service.revokeRoleByAddress("GUNKNOWN", RoleName.USER)).rejects.toThrow(
      "User not found",
    );
  });

  it("creates missing default roles with descriptions", async () => {
    const { service, roleRepo } = setup();
    roleRepo.findOne.mockResolvedValue(null);

    await service.initializeDefaultRoles();

    expect(roleRepo.create).toHaveBeenCalledTimes(4);
    expect(roleRepo.save).toHaveBeenCalledWith(
      expect.objectContaining({
        name: RoleName.ADMIN,
        permissions: ROLE_PERMISSIONS[RoleName.ADMIN],
        description: "Administrator with full system access",
      }),
    );
  });

  it("refreshes permissions on existing default roles without recreating them", async () => {
    const { service, roles, roleRepo } = setup();
    roles.forEach((entry) => {
      entry.permissions = [];
    });

    await service.initializeDefaultRoles();

    expect(roleRepo.create).not.toHaveBeenCalled();
    expect(roleRepo.save).toHaveBeenCalledTimes(4);
    roles.forEach((entry) => {
      expect(entry.permissions).toEqual(ROLE_PERMISSIONS[entry.name]);
    });
  });
});
