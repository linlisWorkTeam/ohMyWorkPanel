import { checkedAvatar } from "../accounts/profile";
import type { Group } from "../types";

export type GroupIdentity = { name: string; avatar: string | null };
export type GroupProfile = GroupIdentity & { groupId: string; canEdit: boolean; canManage?: boolean };
export type GroupProfileClient = {
  listGroupProfiles(): Promise<GroupProfile[]>;
  updateGroupProfile(groupId: string, input: GroupIdentity): Promise<GroupProfile>;
};
export type Profiles = ReadonlyMap<string, GroupProfile>;

export function checkedGroupInput({ name, avatar }: GroupIdentity): GroupIdentity {
  if (/\p{Cc}/u.test(name) || !name.trim() || Array.from(name.trim()).length > 64) {
    throw new Error("群名称需为 1～64 个字符，不能包含控制字符。");
  }
  return { name: name.trim(), avatar: avatar === null ? null : checkedAvatar(avatar) };
}

function checkedRow({ groupId, name, avatar, canEdit, canManage }: GroupProfile): GroupProfile {
  return { groupId, name, avatar: avatar === null ? null : checkedAvatar(avatar), canEdit: canEdit === true, canManage };
}

// Keep permission and image data out of the group state shared by existing commands.
export function projectGroup(group: Group, profiles: Profiles) {
  const row = profiles.get(group.id);
  return row && row.name !== group.name ? { ...group, name: row.name } : group;
}

export function createDirectory(client: GroupProfileClient, publish: (profiles: Profiles) => void) {
  let profiles: Profiles = new Map();
  let generation = 0;
  let session = 0;
  async function reload() {
    const request = ++generation;
    try {
      const entries = await client.listGroupProfiles();
      if (request !== generation) return;
      profiles = new Map(entries.map(row => [row.groupId, checkedRow(row)]));
    } catch {
      if (request !== generation) return;
      profiles = new Map();
    }
    publish(profiles);
  }

  async function save(groupId: string, input: GroupIdentity) {
    const request = generation;
    const scope = session;
    const updated = checkedRow(await client.updateGroupProfile(groupId, input));
    if (updated.groupId !== groupId) throw new Error("群编号不匹配。");
    if (scope !== session) return;
    // A newer event or a concurrent save may have changed the authoritative profile.
    if (request !== generation) return reload();
    ++generation;
    profiles = new Map(profiles).set(groupId, updated);
    publish(profiles);
  }

  function clear() {
    ++session;
    ++generation;
    profiles = new Map();
  }
  return { reload, save, clear };
}
