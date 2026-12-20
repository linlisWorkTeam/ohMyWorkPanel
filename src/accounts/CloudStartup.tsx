import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { api } from "../api";
import { FormField, PageHeader, PageShell, UiButton } from "../components/ui";
import { ProductName } from "../components/ui";
import { cloudSetupRequired, claimCloudAdmin, type CloudAuth } from "./cloudSetup";
import "./cloudStartup.css";

type Props = {
  children: ReactNode;
  onAuthed: (auth: CloudAuth) => void;
  onError: (message: string) => void;
};

/** Mounted only on the Web login route, after any existing session was checked. */
export function CloudStartup({ children, onAuthed, onError }: Props) {
  const [step, setStep] = useState<"checking" | "failed" | "setup" | "login">("checking");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    if (step !== "checking") return;
    let active = true;
    cloudSetupRequired().then(
      required => { if (active) setStep(required ? "setup" : "login"); },
      () => { if (active) setStep("failed"); },
    );
    return () => { active = false; };
  }, [step]);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy) return;
    const form = event.currentTarget;
    const data = new FormData(form);
    setError("");
    setBusy(true);
    try {
      const result = await claimCloudAdmin(
        String(data.get("code")), String(data.get("password")), String(data.get("confirmation")), api.login,
      );
      form.reset();
      if ("auth" in result) {
        onAuthed(result.auth);
      } else {
        onError(result.message);
        setStep("login");
      }
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : "设置失败，请重试。");
    } finally {
      setBusy(false);
    }
  }

  if (step === "login") return children;
  return (
    <main className="auth-screen cloud-startup">
      <PageShell className="auth-card">
        <ProductName />
        {step === "checking" && <p className="auth-hint" role="status">正在检查管理员设置…</p>}
        {step === "failed" && (
          <>
            <p className="auth-error" role="alert">无法检查云端管理员状态，请确认服务已启动。</p>
            <UiButton onClick={() => setStep("checking")}>重新检查</UiButton>
          </>
        )}
        {step === "setup" && (
          <>
            <PageHeader title="设置云端管理员" description={
              <>为管理员账号 <strong>root</strong> 创建密码。完成后将自动登录此工作台。</>
            } />
            <form method="post" onSubmit={submit}>
              <FormField label="设置码" hint={
                <>请读取服务器数据目录中的 <code>web-setup-code</code> 文件。服务重启后请使用新码。</>
              }>
                <input name="code" type="password" autoComplete="off" required disabled={busy} />
              </FormField>
              <FormField label="管理员密码" hint="至少 16 个 UTF-8 字节，例如 16 个英文字母或 6 个常用汉字。">
                <input name="password" type="password" autoComplete="new-password" required disabled={busy} />
              </FormField>
              <FormField label="确认密码">
                <input name="confirmation" type="password" autoComplete="new-password" required disabled={busy} />
              </FormField>
              {error && <div className="auth-error" role="alert">{error}</div>}
              <UiButton variant="primary" type="submit" disabled={busy} aria-busy={busy}>
                {busy ? "正在创建…" : "创建管理员"}
              </UiButton>
            </form>
          </>
        )}
      </PageShell>
    </main>
  );
}
