import { useEffect, useState, type FormEvent } from "react";
import { api, setAuthToken } from "../api";
import { ThemeSwitcher } from "../theme";
import { FormField, PageShell, ProductName, UiButton } from "../components/ui";
import type { InvitePreview } from "../types";
import { saveAuthUser } from "./authSession";
import { inviteLifetime, joinCurrentInvitation, invalidInviteNotice, normalizeCode } from "./invitations";
import "./invitations.css";

export function parseInviteTokenFromPath(pathname: string): string | null {
  const m = pathname.match(/^\/invite\/([^/]+)\/?$/);
  return m ? normalizeCode(m[1]) : null;
}

export function InviteCodeForm({ preview, cancel }: { preview: (token: string) => void; cancel: () => void }) {
  const [invalid, setInvalid] = useState(false);
  return (
    <>
      <h1>使用邀请码</h1>
      <form method="post" className="modal-form auth-form invite-entry" onSubmit={event => {
        event.preventDefault();
        const code = normalizeCode(String(new FormData(event.currentTarget).get("code")));
        if (code) preview(code);
        else setInvalid(true);
      }}>
        <FormField label="邀请码" hint="输入管理员提供的完整邀请码。预览不会消耗邀请。">
          <input type="password" name="code" required autoComplete="off" autoFocus />
        </FormField>
        {invalid && <div role="alert" className="auth-error">请输入完整邀请码，无需粘贴链接。</div>}
        <UiButton variant="primary" type="submit">预览邀请</UiButton>
        <UiButton type="button" onClick={cancel}>返回登录</UiButton>
      </form>
    </>
  );
}

export function InviteLanding({ token, onDone }: { token: string; onDone: () => void }) {
  const [preview, setPreview] = useState<InvitePreview | null>(null);
  const [loadError, setLoadError] = useState(false);
  const [mode, setMode] = useState<"login" | "register">("login");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let disposed = false;
    void api.getInvitePreview(token).then(
      value => { if (!disposed) setPreview(value); },
      () => { if (!disposed) setLoadError(true); },
    );
    return () => { disposed = true; };
  }, [token]);

  function finish() {
    window.history.replaceState({}, "", "/");
    onDone();
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!preview?.valid || busy) return;
    const data = new FormData(event.currentTarget);
    setBusy(true);
    setError(null);
    try {
      const result = await joinCurrentInvitation(api, mode, token, String(data.get("username")), String(data.get("password")));
      if (result.blocked) {
        setPreview(result.blocked);
        return;
      }
      const { auth } = result;
      setAuthToken(auth.token);
      saveAuthUser({
        userId: auth.user_id,
        username: auth.username,
        isAdmin: Boolean(auth.isAdmin ?? auth.is_admin),
      });
      finish();
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : "加入失败，请重试。");
    } finally {
      setBusy(false);
    }
  }

  return (
    <main className="auth-screen invite-landing">
      <PageShell className="auth-card">
        <header className="auth-header"><ProductName /><ThemeSwitcher /></header>
        <h1>加入群组</h1>
        {loadError && <p role="alert">无法读取邀请，请检查邀请码或网络连接。</p>}
        {preview && !preview.valid && (
          <p role="alert">{invalidInviteNotice(preview.reason)}</p>
        )}
        {preview?.valid && (
          <>
            <p>邀请你以 <strong>{preview.displayName}</strong> 加入「{preview.groupName}」</p>
            <p className="auth-hint">{inviteLifetime(preview.expiresAt)}</p>
            <div className="auth-tabs" role="group" aria-label="选择加入方式">
              {(["login", "register"] as const).map(tab => (
                <button key={tab} type="button" className={mode === tab ? "active" : ""}
                  aria-pressed={mode === tab} disabled={busy} onClick={() => { setMode(tab); setError(null); }}>
                  {tab === "login" ? "已有账号" : "注册账号"}
                </button>
              ))}
            </div>
            <form key={mode} method="post" className="modal-form auth-form" onSubmit={submit}>
              <FormField label="用户名">
                <input name="username" placeholder="用户名" autoComplete="username" disabled={busy} required />
              </FormField>
              <FormField label="密码">
                <input name="password" type="password" placeholder="密码" disabled={busy} required
                  autoComplete={mode === "login" ? "current-password" : "new-password"} />
              </FormField>
              {error && <p className="auth-error" role="alert">{error}</p>}
              <UiButton variant="primary" type="submit" disabled={busy}>
                {busy ? "处理中…" : mode === "login" ? "登录并加入" : "注册并加入"}
              </UiButton>
            </form>
          </>
        )}
        <UiButton type="button" disabled={busy} onClick={finish}>返回登录</UiButton>
      </PageShell>
    </main>
  );
}
