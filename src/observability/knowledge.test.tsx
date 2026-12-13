import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Experience, Member } from "../types";
import { api as desktop } from "../api";
import { api as legacy } from "../api-tauri";
import { messagesForDisplay } from "../chat/chatUi";
import { ExperiencePanel } from "./ExperiencePanel";

const item: Experience = { id: "secret", groupId: "a", sourceMemberId: "admin", title: "指南", content: "旧经验",
  tags: "旧版", createdAt: 1, updatedAt: 5 };

describe("project knowledge permissions", () => {
  afterEach(() => vi.unstubAllGlobals());
  it("keeps all transports read-only even when called outside the panel", async () => {
    const request = vi.fn(async () => Response.json([]));
    vi.stubGlobal("fetch", request);
    vi.stubGlobal("location", { protocol: "http:", host: "desktop.test" });
    const { api: web } = await import("../api-web");
    for (const api of [desktop, legacy, web]) {
      await expect(api.saveExperience(item)).rejects.toThrow("管理员 Agent");
      await expect(api.deleteExperience(item.id)).rejects.toThrow("管理员 Agent");
    }
    expect(request).not.toHaveBeenCalled();
    await web.queryExperiences("a/b", "标题 & 记录", 50);
    expect(request).toHaveBeenCalledWith("/api/experiences?groupId=a%2Fb&query=" + encodeURIComponent("标题 & 记录") + "&limit=50", expect.anything());
  });

  it("keeps the former experience panel readable without a direct editor", () => {
    const html = renderToStaticMarkup(<ExperiencePanel groupId="a" members={[]} />);
    expect(html).toContain("搜索");
    expect(html).not.toMatch(/＋ 记录|请求新增|保存经验/);
  });

  it("shows the request text in chat without exposing the internal target", () => {
    const text = "请修改项目知识 secret 5\n核对版本";
    const record = { id: "m", senderMemberId: "u", groupId: "a", status: "completed", createdAt: 2, content: text, parentRunId: null };
    const [request] = messagesForDisplay([record], [{ id: "u", kind: "user" } as Member]);
    expect(request.content).toBe("请修改项目知识\n核对版本");
    expect(record.content).toBe(text);
  });
});
