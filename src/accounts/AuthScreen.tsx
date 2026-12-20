import { useState, type FormEvent } from "react";
import { api } from "../api";
import { FormField, PageShell, ProductName, UiButton } from "../components/ui";
import { InviteCodeForm } from "./InviteLanding";
import type { CloudAuth } from "./cloudSetup";

interface Props {
  error: string | null;
  onError: (msg: string | null) => void;
  onAuthed: (result: CloudAuth) => void;
  onPreview: (token: string) => void;
}

export function AuthScreen({ error, onError, onAuthed, onPreview }: Props) {
  const [enterCode, setEnterCode] = useState(false);
  const [busy, setBusy] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy) return;
    const data = new FormData(event.currentTarget);
    setBusy(true);
    onError(null);
    try {
      onAuthed(await api.login(String(data.get("username")).trim(), String(data.get("password"))));
    } catch (reason) {
      onError(reason instanceof Error ? reason.message : "登录失败，请重试。");
    } finally {
      setBusy(false);
    }
  }

  return (
    <main className="auth-screen web-login">
      <PageShell className="auth-card">
        <ProductName />
        {enterCode ? (
          <InviteCodeForm preview={onPreview} cancel={() => setEnterCode(false)} />
        ) : (
          <>
            <h1>登录</h1>
            <p className="auth-hint">使用已有账号登录。首次加入请打开邀请链接或输入邀请码。</p>
            <form className="modal-form auth-form" method="post" onSubmit={submit}>
              <FormField label="用户名"><input name="username" autoFocus required autoComplete="username" placeholder="用户名" /></FormField>
              <FormField label="密码"><input name="password" type="password" required autoComplete="current-password" placeholder="密码" /></FormField>
              {error && <div className="auth-error" role="alert">{error}</div>}
              <UiButton variant="primary" className="primary-wide" type="submit" disabled={busy} aria-busy={busy}>
                {busy ? "正在登录…" : "进入 ohMyWorkPanel"}
              </UiButton>
            </form>
            <UiButton type="button" disabled={busy} onClick={() => { setEnterCode(true); onError(null); }}>
              使用邀请码
            </UiButton>
          </>
        )}
      </PageShell>
    </main>
  );
}
