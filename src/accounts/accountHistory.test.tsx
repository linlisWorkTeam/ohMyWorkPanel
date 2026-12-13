import { renderToStaticMarkup as render } from "react-dom/server";
import { expect, it } from "vitest";
import { ScenePage } from "../design/PreviewPages";
import { PreviewWorkbench } from "../design/PreviewWorkbench";
import { ChatTranscript } from "../shell/ChatTranscript";
import { MemberDetail } from "../members/MemberDetail";
import { Roster } from "../shell/Roster";
import type { Group, Member, Message } from "../types";
import { resolveSenderMemberId } from "./authSession";

const noop = () => {};
const group = { id: "g", name: "测试", groupKind: "project", ownerMemberId: "former" } as Group;
const former = { id: "former", kind: "user", authUserId: "old", isActive: false, displayName: "小乔（已删除）" } as Member;
const active = { ...former, id: "me", authUserId: "current", isActive: true, displayName: "昵称（已删除）" };
const members = [former, active];
const messages = [{ id: "m", senderMemberId: former.id, content: "历史消息", createdAt: 1 } as Message];
const onlineUserIds = new Set(["old"]);

it("keeps inactive senders in both transcripts without counting them as present", () => {
  const classic = render(<ChatTranscript members={members} messages={messages} runs={[]}
    viewerMemberId={active.id} canChangeRun={() => false} onRun={noop} />);
  const preview = render(<PreviewWorkbench current={{ group, members, messages, runs: [] }}
    groups={[group]} archived={[]} onlineUserIds={onlineUserIds} connected view="chat" goalBar={null}
    goalLabel={null} goalPage={null} knowledgePage={null} goalStrip={null} pendingGoalChange={false}
    senderMemberId={active.id} isAdmin={false} onSelectGroup={noop} onCreateGroup={noop} onView={noop}
    quote={null} onQuote={noop} onSend={noop} onMember={noop} onReview={noop} queuePanel={null}
    versionNotice={() => null} versionMemberId={null} canChangeRun={() => false} onCancelRun={noop}
    onOpenSettings={noop} onRefresh={noop} />);
  for (const html of [classic, preview]) {
    expect(html).toContain("历史消息");
    expect(html.split(former.displayName)).toHaveLength(2);
  }
  expect(preview).toContain("1 位成员");
  expect(preview).toContain(active.displayName);
});

it("ignores stale presence and relies on active status, never the displayed name", () => {
  const scene = render(<ScenePage group={group} members={members} runs={[]} onlineUserIds={onlineUserIds}
    isAdmin={false} senderMemberId={active.id} goalBar={null} light={false} onToggleLight={noop}
    onMember={noop} onRefresh={noop} onView={noop} />);
  expect(scene).not.toContain(former.displayName);
  expect(scene).toContain(active.displayName);
  const roster = render(<Roster members={members} group={group} runs={[]} onlineUserIds={onlineUserIds}
    canManageMembers={false} onAdmin={noop} onRemove={noop} onDetect={noop} onModel={noop}
    canChangeRun={() => false} onCancelRun={noop} />);
  expect(roster).not.toContain("在线");
});

it("does not show a former member as online or offer to remove them again", () => {
  const detail = render(<MemberDetail member={former} group={{ ...group, ownerMemberId: active.id }}
    runs={[]} detecting={false} onlineUserIds={onlineUserIds} isAdmin onClose={noop} onDetect={noop}
    onAdmin={noop} onRemove={noop} onModel={noop} onApiKey={noop} onError={noop} />);
  expect(detail).toContain(former.displayName);
  expect(detail).not.toContain("<dd>在线</dd>");
  expect(detail).not.toContain("移出群");
});

it("never sends a new message under an inactive identity, including admin fallback", () => {
  expect(resolveSenderMemberId(members, former.id, former.authUserId, false)).toBeNull();
  expect(resolveSenderMemberId(members, former.id, "other-admin", true)).toBeNull();
  expect(resolveSenderMemberId(members, former.id, active.authUserId, false)).toBe(active.id);
});
