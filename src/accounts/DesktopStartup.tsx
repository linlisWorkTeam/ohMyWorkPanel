import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { ButtonGroup, FormField, PageHeader, PageSection, PageShell, ProductName, UiButton } from "../components/ui";
import { DesktopGuide, DesktopUsername, desktopSetup, type DesktopEnvironment, type Startup } from "./desktopSetup";
import { AgentSetup, CliSetup } from "./AgentSetup";
import "./desktopStartup.css";

function message(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}

export function DesktopStartup({ children }: { children: ReactNode }) {
  const [state, setState] = useState<Startup>();
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  const [saving, setSaving] = useState(false);
  const [openGuide, setOpenGuide] = useState(false);

  useEffect(() => {
    let active = true;
    desktopSetup.startup().then(
      value => { if (active) setState(value); },
      reason => { if (active) setError(message(reason)); },
    );
    return () => { active = false; };
  }, [attempt]);

  async function save(action: () => Promise<Startup>) {
    setSaving(true);
    setError("");
    try {
      setState(await action());
    } catch (reason) {
      setError(message(reason));
    } finally {
      setSaving(false);
    }
  }

  function create(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const username = String(data.get("username")).trim();
    const password = String(data.get("password"));
    if (!username) return setError("请输入用户名。");
    if (!password.trim() || new TextEncoder().encode(password).length < 16) return setError("请设置至少 16 字节的非空白密码。");
    if (password !== data.get("confirm")) return setError("两次输入的密码不一致，请重新确认。");
    void save(() => desktopSetup.create(username, password));
  }

  const resume = () => void save(desktopSetup.resume);
  const finish = () => void save(async () => {
    const next = await desktopSetup.finish();
    setOpenGuide(true);
    return next;
  });
  if (state?.step === "ready" && state.guideAccess !== "empty") {
    const guide = state.guideAccess ? { access: state.guideAccess, openGuide, resume, saving, error } : null;
    return <DesktopUsername.Provider value={state.username}>
      <DesktopGuide.Provider value={guide}>{children}</DesktopGuide.Provider>
    </DesktopUsername.Provider>;
  }
  const alert = error && <p role="alert" className="desktop-setup-error">{error}</p>;

  return (
    <main className="desktop-setup">
      <PageShell>
        <div className="desktop-setup-brand">
          <ProductName />
          {state && state.step !== "ready" && <span>初次设置 · {state.step === "admin" ? 1 : 2} / 2</span>}
        </div>
        {state?.step === "ready" && <>
          <PageHeader title="工作台暂无可用成员" description="配置 ChatBot 或可用的 Agent CLI 后就能进入引导群。创建项目群还需要可用的 CLI。" />
          <PageSection>
            {alert}
            <UiButton variant="primary" disabled={saving} onClick={resume}>继续配置</UiButton>
          </PageSection>
        </>}
        {!state && <PageSection>
          {alert || <p role="status">正在读取本地设置…</p>}
          {error && <UiButton onClick={() => { setError(""); setAttempt(n => n + 1); }}>重新加载</UiButton>}
        </PageSection>}
        {state?.step === "admin" && <>
          <PageHeader title="创建本地管理员" description="账号保存在这台电脑上。下次启动时会自动进入工作台或继续未完成的设置。" />
          <PageSection>
            <form onSubmit={create}>
              <FormField label="用户名"><input name="username" autoComplete="username" required disabled={saving} /></FormField>
              <FormField label="设置密码" hint="至少 16 字节。使用英文字母或数字时，至少需要 16 个字符。">
                <input name="password" type="password" autoComplete="new-password" required disabled={saving} />
              </FormField>
              <FormField label="确认密码"><input name="confirm" type="password" autoComplete="new-password" required disabled={saving} /></FormField>
              {alert}
              <ButtonGroup align="stretch"><UiButton type="submit" variant="primary" disabled={saving}>
                {saving ? "正在创建…" : "创建管理员"}
              </UiButton></ButtonGroup>
            </form>
          </PageSection>
        </>}
        {state?.step === "environment" && <EnvironmentStep username={state.username} saving={saving}
          error={alert} finish={finish} />}
      </PageShell>
    </main>
  );
}

function EnvironmentStep({ username, saving, error, finish }: {
  username: string; saving: boolean; error: ReactNode; finish: () => void;
}) {
  const [environment, setEnvironment] = useState<DesktopEnvironment>();
  const [failure, setFailure] = useState("");
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let active = true;
    desktopSetup.detect().then(
      value => { if (active) setEnvironment(value); },
      reason => { if (active) setFailure(message(reason)); },
    );
    return () => { active = false; };
  }, [attempt]);
  const [installing, setInstalling] = useState("");
  const [confirming, setConfirming] = useState(false);
  const [configBusy, setConfigBusy] = useState(false);
  const detecting = !environment && !failure;
  function detect() {
    setFailure("");
    setEnvironment(undefined);
    setAttempt(n => n + 1);
  }
  const busy = saving || confirming || !!installing;
  return <>
    <PageHeader title="检查运行环境" description={`${username}，检测结果不代表已登录。确认登录或保存密钥后，选择“完成初始化”。也可跳过，已保存的配置会保留。`} />
    <PageSection>
      {error}
      <div className="desktop-step-actions">
        <UiButton variant="primary" disabled={busy || !environment || configBusy} onClick={finish}>完成初始化</UiButton>
        <UiButton disabled={saving} onClick={finish}>跳过初始化</UiButton>
      </div>
      <div className="desktop-step-tools">
        <strong>本机工具</strong>
        <UiButton size="sm" disabled={busy || detecting} onClick={detect}>重新检测</UiButton>
      </div>
      {detecting && <p role="status">正在检测 Node.js 和 Agent CLI…</p>}
      {failure && <p className="desktop-setup-error" role="alert">{failure}</p>}
      {environment && <CliSetup environment={environment} disabled={busy} installing={installing} setConfirming={setConfirming}
        setInstalling={setInstalling} detect={detect} />}
      <AgentSetup disabled={busy} setConfigBusy={setConfigBusy} detect={detect} />

    </PageSection>
  </>;
}
