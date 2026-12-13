import { createContext, useCallback, useContext, useEffect, useMemo, useState } from "react";
import type { Member } from "../types";
import type { AccountClient } from "./accountActions";
import type { Profile } from "./profile";

type Scope = {
  groupId?: string;
  byMember: ReadonlyMap<string, Profile>;
  refresh: () => void;
};
const empty = new Map<string, Profile>();
export const MemberProfiles = createContext<Scope>({ byMember: empty, refresh: () => {} });

export function useGroupProfiles(client: AccountClient | null, groupId?: string, viewerId?: string): Scope {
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
  const byMember = snapshot?.request === request ? snapshot.byMember : empty;
  return useMemo(() => ({ groupId, byMember, refresh }), [groupId, byMember, refresh]);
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
  if (profile?.avatar) return <img className="member-avatar" alt="" src={profile.avatar} />;
  return Array.from(profile?.nickname || member?.displayName || "?")[0];
}
