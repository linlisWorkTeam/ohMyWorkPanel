import { createContext, useCallback, useContext, useEffect, useMemo, useState } from "react";
import type { Member } from "../types";
import type { AccountClient } from "./accountActions";
import type { Profile } from "./profile";
import type { workerProfiles } from "../members/workerProfile";

type Scope = {
  groupId?: string;
  workerAvatars?: ReadonlyMap<string, string | null>;
  publishAvatar?: (memberId: string, avatar: string | null) => void;
  byMember: ReadonlyMap<string, Profile>;
  refresh: () => void;
};
const empty = new Map<string, Profile>();
export const MemberProfiles = createContext<Scope>({ byMember: empty, refresh: () => {} });

export function useGroupProfiles(
  client: AccountClient | null, groupId?: string, viewerId?: string,
  workers?: Pick<ReturnType<typeof workerProfiles>, "listWorkerProfiles">,
): Scope {
  const [revision, setRevision] = useState(0);
  const refresh = useCallback(() => setRevision(n => n + 1), []);
  // Bind every response to this particular selection, including A → B → A and resets.
  const request = useMemo(() => ({ client, groupId, viewerId, revision }), [client, groupId, viewerId, revision]);
  const [snapshot, setSnapshot] = useState<{ request: typeof request; byMember: Map<string, Profile> }>();
  useEffect(() => {
    if (!request.client || !request.groupId || !request.viewerId) {
      setSnapshot(undefined);
      return;
    }
    let active = true;
    void request.client.profiles(request.groupId).then(rows => {
      if (active) setSnapshot({ request, byMember: new Map(rows.map(row => [row.memberId, row])) });
    }).catch(() => { if (active) setSnapshot(undefined); });
    return () => { active = false; };
  }, [request]);
  const [avatars, setAvatars] = useState<{ request: typeof request; values: Map<string, string | null> }>();
  useEffect(() => {
    if (!workers || !request.groupId) {
      setAvatars(undefined);
      return;
    }
    let active = true;
    void workers.listWorkerProfiles(request.groupId).then(rows => {
      if (!active) return;
      setAvatars(previous => {
        const values = new Map(rows.map(row => [row.memberId, row.avatar]));
        // Preserve a confirmed local change that arrived before this initial list.
        if (previous?.request === request) previous.values.forEach((value, id) => values.set(id, value));
        return { request, values };
      });
    }).catch(() => { if (active) setAvatars(previous => previous?.request === request ? previous : undefined); });
    return () => { active = false; };
  }, [workers, request]);
  const publishAvatar = useCallback((memberId: string, avatar: string | null) => {
    setAvatars(previous => {
      const values = new Map(previous?.request === request ? previous.values : undefined);
      values.set(memberId, avatar);
      return { request, values };
    });
  }, [request]);
  const byMember = snapshot?.request === request ? snapshot.byMember : empty;
  const workerAvatars = avatars?.request === request ? avatars.values : undefined;
  return useMemo(() => ({ groupId, byMember, workerAvatars, refresh, publishAvatar }),
    [groupId, byMember, workerAvatars, refresh, publishAvatar]);
}

function useProfile(member?: Member) {
  const scope = useContext(MemberProfiles);
  if (!member || !scope.groupId || scope.groupId !== member.groupId || !member.isActive
    || member.kind !== "user" || !member.authUserId || member.invitePending) return;
  return scope.byMember.get(member.id);
}

export function ProfileName({ member }: { member?: Member }) {
  const profile = useProfile(member);
  const name = member?.displayName ?? "已移除成员";
  if (!profile?.nickname || profile.nickname === name) return name;
  return <span className="member-profile-name"><bdi>{profile.nickname}</bdi>（<bdi>{name}</bdi>）</span>;
}

export function ProfileAvatar({ member }: { member?: Member }) {
  const profile = useProfile(member);
  const scope = useContext(MemberProfiles);
  const avatar = member && member.groupId === scope.groupId && member.kind !== "user"
    ? scope.workerAvatars?.get(member.id) : profile?.avatar;
  if (avatar) return <img className="member-avatar" alt="" src={avatar} />;
  return Array.from(profile?.nickname || member?.displayName || "?")[0];
}
