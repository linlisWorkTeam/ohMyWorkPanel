import { requiresAuth } from "../api";
import { UiButton } from "../components/ui";
import type { Group, Member } from "../types";
import { canDetectMember, blockedRuntime } from "./memberForm";

type Props = {
  group: Group;
  member: Member;
  isAdmin: boolean;
  detecting?: boolean;
  busy?: boolean;
  onDetect?: (member: Member) => void;
};

export function MemberDetection({ member, group, isAdmin, detecting, busy, onDetect }: Props) {
  if (!isAdmin || !onDetect || member.groupId !== group.id || group.archived || group.isSystem ||
      !canDetectMember(member)) return null;
  return <div className="cli-switch">
    <UiButton type="button" disabled={detecting || busy} onClick={() => onDetect(member)}>
      {detecting ? "检测中…" : blockedRuntime(member) ? "重新检测" : "检测"}
    </UiButton>
    {requiresAuth && <small>仅检查服务器运行环境和配置，不代表已登录。</small>}
  </div>;
}
