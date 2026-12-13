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
const self = { id: "self", username: "user", isAdmin: true, online: true, isSelf: true };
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
        expect(page.includes("账号管理")).toBe(isAdmin);
        expect(page.includes("刷新账号")).toBe(isAdmin);
      }
    }
  });

  it("does not offer web account actions on desktop", () => {
    env.web = false;
    for (const page of pages(true)) expect(page).not.toMatch(/修改密码|账号管理|刷新账号/);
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
