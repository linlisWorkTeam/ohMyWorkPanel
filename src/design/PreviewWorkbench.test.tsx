import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";

import { PreviewWorkbench, type PreviewWorkbenchProps } from "./PreviewWorkbench";

const noop = () => undefined;

function emptyWorkbench(isAdmin: boolean) {
  const props: PreviewWorkbenchProps = {
    groups: [],
    archived: [],
    current: null,
    onlineUserIds: null,
    connected: true,
    view: "chat",
    goalBar: null,
    senderMemberId: null,
    userName: "viewer",
    isAdmin,
    onSelectGroup: noop,
    onGroupCreated: noop,
    onView: noop,
    onSend: noop,
    onMember: noop,
    onReview: noop,
    onCancelRun: noop,
    onOpenSettings: noop,
    onRefresh: noop,
  };
  return renderToStaticMarkup(<PreviewWorkbench {...props} />);
}

it.each([true, false])("renders the workbench empty state with the appropriate create action (admin: %s)", (isAdmin) => {
  const html = emptyWorkbench(isAdmin);
  expect(html).toContain("这里还没有群聊");
  expect(html).not.toContain('aria-label="消息内容"');
  expect(html.includes("新建群聊")).toBe(isAdmin);
});
