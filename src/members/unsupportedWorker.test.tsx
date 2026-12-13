import { renderToStaticMarkup as render } from "react-dom/server";
import { expect, it } from "vitest";
import { AgentsPage } from "../design/PreviewPages";
import { checkWorkerMentions, findMentionedMemberIds } from "../chat/mentions";
import type { Group, Member } from "../types";
import { MemberDetail } from "./MemberDetail";
import { adminAction } from "./projectAdmin";

const group = { id: "g", groupKind: "chat" } as Group;
const noop = () => {};

it.each(["connecter-remote", "third-party", "custom", "constructor"])(
  "keeps %s history and removal available without detection, dispatch or settings", adapter => {
    const member = { id: "a", groupId: group.id, kind: "agent", displayName: "历史成员", adapter,
      isActive: true, runtimeStatus: "ready", roleDescription: "历史角色" } as Member;
    const detail = render(<MemberDetail member={member} group={group} runs={[]} isAdmin detecting={false}
      onClose={noop} onAdmin={noop} onRemove={noop} onModel={noop} onApiKey={noop} onDetect={noop}
      onError={noop} onRefresh={async () => {}} />);
    for (const label of ["历史成员", "历史角色", "接入已停用", "移出群"]) expect(detail).toContain(label);
    expect(detail).not.toMatch(/>检测<|编辑成员资料|切换 CLI|已就绪|配置面板工具/);
    const html = render(<AgentsPage group={group} members={[member]} isAdmin runs={[]}
      onlineUserIds={null} senderMemberId={null} goalBar={null} light={false}
      onToggleLight={noop} onView={noop} onMember={noop} onRefresh={noop} />);
    expect(html).toContain("接入已停用");
    expect(html).toContain("查看详情");
    expect(html).toMatch(/<button[^>]*disabled[^>]*>↻ 检测环境/);
    expect(adminAction(group, member)).toBeNull();
    expect(findMentionedMemberIds("@历史成员", [member])).toEqual([]);
    expect(() => checkWorkerMentions("@历史成员", [], [member])).toThrow();
  },
);
