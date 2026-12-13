import { renderToStaticMarkup as render } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { ThemeProvider } from "../theme";
import { SettingsPage } from "../settings/SettingsPage";
import { AgentsPage, SettingsPage as PreviewSettings, type PreviewPageProps } from "../design/PreviewPages";
import { GroupSettingsView } from "../groups/GroupSettingsView";
import { ProjectWorkflowView } from "../workflow/ProjectWorkflowView";
import { MemberDetail } from "../members/MemberDetail";
import type { Group, Member } from "../types";

const group = { id: "group", name: "project", groupKind: "project", workspacePath: "/srv/admin", ownerMemberId: "me" } as Group;
const agent = { id: "bot", groupId: "group", displayName: "Tester", kind: "agent", adapter: "codex", model: "configured", isActive: true, createdAt: 1 } as Member;
const noop = () => {};
const page = {
  group, runs: [], members: [agent], onlineUserIds: null, senderMemberId: "me", goalBar: null,
  onMember: noop, onRefresh: noop, onView: noop,
};
const project = { group, members: [agent], onGroupPatch: noop, onMemberPatch: noop, onError: noop };

describe("server settings belong to platform administrators", () => {
  for (const isAdmin of [false, true]) {
    it("keeps personal controls independent of server management, admin=" + isAdmin, () => {
      const classic = render(<ThemeProvider>
        <SettingsPage isAdmin={isAdmin} sendKeyMode="enter" onSendKeyModeChange={noop} onError={noop} />
      </ThemeProvider>);
      expect(classic).toContain("外观");
      expect(classic).toContain("输入行为");
      expect(classic.includes("运行时")).toBe(isAdmin);
      const props: PreviewPageProps = { ...page, isAdmin };
      const preview = render(<ThemeProvider><PreviewSettings {...props} /></ThemeProvider>);
      for (const html of [classic,preview]) {
        expect(html).toContain("跟随系统");
        for (const text of ["字号", "界面密度", "紧凑", "舒适", "Ctrl/⌘+Enter 发送"]) {
          expect(html).toContain(text);
        }
        expect(html).toContain("浅色");
        expect(html).toContain("深色");
        expect(html).not.toMatch(/Cyberpunk|Industrial|Atlas|Graphite|Forge|Noir|Moss/);
      }
      expect(preview).toContain("外观主题");
      expect(preview.includes("运行时偏好")).toBe(isAdmin);
      expect(preview.includes("保存设置")).toBe(isAdmin);
      expect(render(<AgentsPage {...props} />).includes("检测环境")).toBe(isAdmin);
    });

    it("allows members to identify the configured Agent without editing credentials, admin=" + isAdmin, () => {
      for (const kind of ["agent", "chatbot"] as const) {
        const detail = render(<MemberDetail isAdmin={isAdmin} member={{ ...agent, kind }} group={group}
          runs={[]} detecting={false} onClose={noop} onAdmin={noop} onRemove={noop} onModel={noop}
          onApiKey={noop} onDetect={noop} onError={noop} />);
        expect(detail).toContain("configured");
        expect(detail.includes("更新 API Key")).toBe(isAdmin);
        expect(detail.includes("移出群")).toBe(isAdmin);
        if (!isAdmin) expect(detail).not.toMatch(/<select|type="password"|>检测</);
      }
    });

    it("separates server workspace access from project management, admin=" + isAdmin, () => {
      for (const html of [
        render(<GroupSettingsView {...project} isAdmin={isAdmin} />),
        render(<ProjectWorkflowView {...project} runs={[]} canManage isAdmin={isAdmin} />),
      ]) {
        expect(html.includes("更新群工作区")).toBe(isAdmin);
        expect(html.includes("改工作区")).toBe(isAdmin);
        expect(html.includes("server-path-picker")).toBe(isAdmin);
      }
    });
  }
});
