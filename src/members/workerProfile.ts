import { checkedAvatar } from "../accounts/profile";

export type WorkerProfile = {
  displayName: string;
  roleDescription: string;
  systemPrompt: string;
  avatar: string | null;
};

type WorkerAvatar = Pick<WorkerProfile, "avatar"> & { memberId: string };

export function checkedWorkerProfile({ displayName, roleDescription, systemPrompt, avatar }: WorkerProfile): WorkerProfile {
  if (typeof displayName !== "string" || /\p{Cc}/u.test(displayName) || !displayName.trim() || Array.from(displayName.trim()).length > 64) {
    throw new Error("成员名称需为 1～64 个字符，不能包含控制字符。");
  }
  if (typeof roleDescription !== "string" || roleDescription.includes("\0") || Array.from(roleDescription).length > 4000) {
    throw new Error("角色说明最多 4000 个字符。");
  }
  if (typeof systemPrompt !== "string" || systemPrompt.includes("\0") || Array.from(systemPrompt).length > 8000) {
    throw new Error("专属系统提示最多 8000 个字符。");
  }
  return { displayName: displayName.trim(), roleDescription, systemPrompt, avatar: avatar === null ? null : checkedAvatar(avatar) };
}

export function workerProfiles(client: {
  list(groupId: string): Promise<WorkerAvatar[]>;
  get(groupId: string, memberId: string): Promise<WorkerProfile>;
  update(groupId: string, memberId: string, input: WorkerProfile): Promise<WorkerProfile>;
}) {
  return {
    async listWorkerProfiles(groupId: string): Promise<WorkerAvatar[]> {
      // Project public data explicitly so no private field can enter the shared avatar directory.
      const rows = await client.list(groupId);
      return rows.map(({ memberId, avatar }) => ({ memberId, avatar: avatar === null ? null : checkedAvatar(avatar) }));
    },
    async getWorkerProfile(groupId: string, memberId: string) {
      return checkedWorkerProfile(await client.get(groupId, memberId));
    },
    async updateWorkerProfile(groupId: string, memberId: string, input: WorkerProfile) {
      return checkedWorkerProfile(await client.update(groupId, memberId, checkedWorkerProfile(input)));
    },
  };
}

export function desktopWorkerProfiles(invoke: typeof import("@tauri-apps/api/core").invoke) {
  return workerProfiles({
    list: groupId => invoke("list_worker_profiles", { groupId }),
    get: (groupId, memberId) => invoke("get_worker_profile", { groupId, memberId }),
    update: (groupId, memberId, input) => invoke("update_worker_profile", { groupId, memberId, input }),
  });
}

export function roleSummary(role: string) {
  if (!role || role.length <= 80) return role;
  const chars = Array.from(role.slice(0, 162));
  return chars.length <= 80 ? role : chars.slice(0, 80).join("") + "…";
}
