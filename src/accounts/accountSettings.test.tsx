import { renderToStaticMarkup as render } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ThemeProvider } from "../theme";
import { SettingsPage } from "../settings/SettingsPage";
import { SettingsPage as Preview } from "../design/PreviewPages";

const env = vi.hoisted(() => ({ web: true }));
vi.mock("../api", async importOriginal => ({
  ...await importOriginal<typeof import("../api")>(),
  get webAccounts() { return env.web ? {} : null; },
  get requiresAuth() { return env.web; },
}));

const noop = () => {};
const self = { disabled: false, id: "self", username: "user", isAdmin: true, online: true, isSelf: true };
const other = { ...self, id: "other", username: "managed", isAdmin: false, online: false, isSelf: false };
function pages(isAdmin: boolean) {
  return [
    render(<ThemeProvider>
      <SettingsPage isAdmin={isAdmin} sendKeyMode="enter" onSendKeyModeChange={noop} onError={noop} />
    </ThemeProvider>),
    render(<Preview group={null} runs={[]} members={[]} onlineUserIds={null} senderMemberId={null}
      isAdmin={isAdmin} goalBar={null} light={false} onToggleLight={noop} onMember={noop} onRefresh={noop} onView={noop} />),
  ];
}

afterEach(() => { env.web = true; vi.unstubAllGlobals(); });

describe("web account controls", () => {
  it("offers own password changes in both layouts and limits the directory to admins", () => {
    for (const isAdmin of [false, true]) {
      for (const page of pages(isAdmin)) {
        expect(page).toContain("修改密码");
        expect(page).toContain("注销账号");
        expect(page).toContain("编辑资料");
        expect(page).toContain("任务历史");
        expect(page.includes("账号管理")).toBe(isAdmin);
        expect(page.includes("刷新账号")).toBe(isAdmin);
      }
    }
  });

  it("does not offer web account actions on desktop", () => {
    env.web = false;
    for (const page of pages(true)) expect(page).not.toMatch(/修改密码|账号管理|刷新账号|注销账号|编辑资料|任务历史/);
  });

  it("asks for explicit confirmation and masks all password fields", async () => {
    const { AccountDialog } = await import("./AccountSettings");
    const { webAccounts } = await import("../api-web");
    const props = { client: webAccounts, close: noop, complete: noop };
    const own = render(<AccountDialog {...props} action={{ kind: "change" }} />);
    const reset = render(<AccountDialog {...props} action={{ kind: "reset", account: other }} />);
    const logout = render(<AccountDialog {...props} action={{ kind: "logout", account: other }} />);
    expect(own.match(/type="password"/g)).toHaveLength(3);
    expect(own).toContain("当前密码");
    expect(reset.match(/type="password"/g)).toHaveLength(2);
    expect(reset).toContain("确认重置");
    expect(reset).not.toContain("当前密码");
    expect(logout).not.toContain("<input");
    expect(logout).toContain("确认登出");
    expect(logout).toContain(other.username);
    expect(logout).toContain("取消");
  });

  it("offers a single availability change to other accounts, never to self", async () => {
    const { AccountRow } = await import("./AccountSettings");
    for (const disabled of [true, false]) {
      const own = render(<AccountRow account={{ ...self, disabled }} open={noop} />);
      expect(own).not.toMatch(/禁用账号|启用账号|删除账号/);
      const row = render(<AccountRow account={{ ...other, disabled }} open={noop} />);
      expect(row).toContain("删除账号");
      expect(row.includes("已禁用")).toBe(disabled);
      expect(row.includes("启用账号")).toBe(disabled);
      expect(row.includes("禁用账号")).toBe(!disabled);
    }
  });

  it("explains queue cancellation and login requirements before confirmation", async () => {
    const { AccountDialog } = await import("./AccountSettings");
    const { webAccounts } = await import("../api-web");
    const props = { client: webAccounts, close: noop, complete: noop };
    const disable = render(<AccountDialog {...props} action={{ kind: "disable", account: other }} />);
    const enable = render(<AccountDialog {...props} action={{ kind: "enable", account: { ...other, disabled: true } }} />);
    for (const text of [disable, enable]) {
      expect(text).toContain(other.username);
      expect(text).toContain("重新登录");
      expect(text).toContain("取消");
      expect(text).not.toContain("<input");
    }
    for (const term of ["撤销", "所有群", "等待", "运行中", "历史", "确认禁用"]) expect(disable).toContain(term);
    expect(enable).toContain("确认启用");
    expect(enable).toContain("不会恢复");
  });

  it("requires the correct confirmation for each permanent action", async () => {
    const { AccountDialog } = await import("./AccountSettings");
    const { webAccounts } = await import("../api-web");
    const props = { client: webAccounts, close: noop, complete: noop };
    const own = render(<AccountDialog {...props} action={{ kind: "close" }} />);
    const remove = render(<AccountDialog {...props} action={{ kind: "delete", account: other }} />);
    for (const html of [own, remove]) {
      for (const term of ["不可恢复", "撤销", "所有群", "等待", "运行中", "历史", "取消"]) expect(html).toContain(term);
      expect(html.match(/<input/g)).toHaveLength(1);
    }
    expect(own).toContain('type="password"');
    expect(own).toContain("当前密码");
    expect(own).toContain("确认注销");
    expect(remove).toContain(other.username);
    expect(remove).toContain("确认用户名");
    expect(remove).toContain("确认删除");
  });

  it("shows online and offline status and never targets the current account", async () => {
    const { AccountRow } = await import("./AccountSettings");
    const row = (account: typeof other) => render(<AccountRow account={account} open={noop} />);
    expect(row(self)).toContain("在线");
    expect(row(self)).not.toMatch(/重置密码|强制登出/);
    expect(row(other)).toContain("离线");
    expect(row(other)).toContain("重置密码");
    expect(row(other)).toContain("强制登出");
    expect(row(other)).not.toContain("disabled");
  });
});

describe("sensitive account actions", () => {
  const password = " 一二三四五 ";
  function fields(currentPassword = "old", newPassword = password, confirmation = newPassword) {
    const form = new FormData();
    form.set("currentPassword", currentPassword);
    form.set("newPassword", newPassword);
    form.set("confirmation", confirmation);
    return form;
  }

  async function setup() {
    const fetch = vi.fn(async (_url: string, _options: RequestInit) => Response.json(null));
    vi.stubGlobal("fetch", fetch);
    const { webAccounts } = await import("../api-web");
    const { performAccountAction } = await import("./accountActions");
    return { client: webAccounts, perform: performAccountAction, fetch };
  }

  it("uses distinct routes and sends only the required fields", async () => {
    const { client, perform, fetch } = await setup();
    await perform(client, { kind: "change" }, fields());
    await perform(client, { kind: "reset", account: other }, fields());
    await perform(client, { kind: "logout", account: other }, fields());
    const calls = fetch.mock.calls.map(([url, init]) => [url, init.method, JSON.parse(String(init.body))]);
    expect(calls).toEqual([
      ["/api/account/password", "POST", { currentPassword: "old", newPassword: password }],
      ["/api/admin/accounts/other/password", "POST", { newPassword: password }],
      ["/api/admin/accounts/other/logout", "POST", {}],
    ]);
    expect(fetch.mock.calls.every(([, init]) => init.redirect === "error")).toBe(true);
    await client.list();
    expect(fetch).toHaveBeenLastCalledWith("/api/admin/accounts", expect.objectContaining({ cache: "no-store" }));
  });

  it("deletes another account only after exact username confirmation", async () => {
    const { client, perform, fetch } = await setup();
    const action = { kind: "delete" as const, account: { ...other, disabled: true } };
    const data = fields();
    data.set("username", other.username.toUpperCase());
    await expect(perform(client, action, data)).rejects.toThrow("用户名");
    data.set("username", self.username);
    await expect(perform(client, { ...action, account: self }, data)).rejects.toThrow();
    expect(fetch).not.toHaveBeenCalled();
    data.set("username", other.username);
    fetch.mockResolvedValueOnce(new Response(password, { status: 404 }));
    await expect(perform(client, action, data)).rejects.toThrow("账号不存在或已删除");
    await perform(client, action, data);
    expect(fetch).toHaveBeenLastCalledWith("/api/admin/accounts/other/delete", expect.objectContaining({
      method: "POST", body: JSON.stringify({ username: other.username }),
    }));
  });

  it("only clears the closing session after confirmed success", async () => {
    const { client, perform, fetch } = await setup();
    const { setAuthToken, getAuthToken, onUnauthorized } = await import("./webSession");
    const leave = vi.fn();
    const stop = onUnauthorized(leave);
    const close = (value = password) => perform(client, { kind: "close" }, fields(value));
    try {
      setAuthToken("old");
      await expect(close("")).rejects.toThrow("当前密码");
      expect(fetch).not.toHaveBeenCalled();
      fetch.mockResolvedValueOnce(new Response(password, { status: 409 }))
        .mockResolvedValueOnce(new Response(password, { status: 400 }));
      await expect(close()).rejects.toThrow("最后一名有效管理员不能注销");
      await expect(close()).rejects.toThrow("当前密码");
      expect(getAuthToken()).toBe("old");
      const stale = close();
      setAuthToken("new");
      await expect(stale).rejects.toThrow();
      expect(leave).not.toHaveBeenCalled();
      expect(getAuthToken()).toBe("new");
      await close();
      expect(fetch).toHaveBeenLastCalledWith("/api/account/close", expect.objectContaining({
        method: "POST", body: JSON.stringify({ currentPassword: password }),
      }));
      expect(getAuthToken()).toBeNull();
      expect(leave).toHaveBeenCalledOnce();
    } finally {
      stop();
      setAuthToken(null);
    }
  });

  it("sets an explicit desired state without replaying a stale or self-targeted action", async () => {
    const { client, perform, fetch } = await setup();
    const disabled = { ...other, disabled: true };
    await perform(client, { kind: "disable", account: other }, fields());
    await perform(client, { kind: "enable", account: disabled }, fields());
    for (const kind of ["disable", "enable"] as const) {
      await expect(perform(client, { kind, account: { ...self, disabled: kind === "enable" } }, fields())).rejects.toThrow();
      await expect(perform(client, { kind, account: kind === "disable" ? disabled : other }, fields())).rejects.toThrow();
    }
    expect(fetch.mock.calls.map(([url, init]) => [url, init.method, JSON.parse(String(init.body))])).toEqual([
      ["/api/admin/accounts/other/enabled", "POST", { enabled: false }],
      ["/api/admin/accounts/other/enabled", "POST", { enabled: true }],
    ]);
  });

  it("rejects self-targeting, missing current passwords, short UTF-8 input and typos", async () => {
    const { client, perform, fetch } = await setup();
    for (const kind of ["reset", "logout"] as const) {
      await expect(perform(client, { kind, account: self }, fields())).rejects.toThrow();
    }
    for (const data of [fields(""), fields("old", "一二三四五"), fields("old", " ".repeat(16)), fields("old", password, "x")]) {
      await expect(perform(client, { kind: "change" }, data)).rejects.toThrow();
    }
    expect(fetch).not.toHaveBeenCalled();
  });

  it("never displays backend details or transport errors containing submitted values", async () => {
    const { client, perform, fetch } = await setup();
    fetch.mockResolvedValueOnce(new Response(password, { status: 400 })).mockRejectedValueOnce(new Error(password));
    for (let n = 0; n < 2; n++) {
      const promise = perform(client, { kind: "change" }, fields());
      await expect(promise).rejects.toThrow();
      await expect(promise).rejects.not.toThrow(password.trim());
    }
  });
});
