import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { Badge, ButtonGroup, FormField, PageHeader, PageSection, PageShell, UiButton } from "../components/ui";
import { DesktopUsername, desktopSetup, type DesktopEnvironment, type Startup } from "./desktopSetup";
import "./desktopStartup.css";

function message(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}

export function DesktopStartup({ children }: { children: ReactNode }) {
  const [state, setState] = useState<Startup>();
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  const [saving, setSaving] = useState(false);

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

  if (state?.step === "ready") return <DesktopUsername.Provider value={state.username}>{children}</DesktopUsername.Provider>;
  const alert = error && <p role="alert" className="desktop-setup-error">{error}</p>;

  return (
    <main className="desktop-setup">
      <PageShell>
        <div className="desktop-setup-brand">
          <strong>ohMyWorkPanel</strong>
          {state && <span>初次设置 · {state.step === "admin" ? 1 : 2} / 2</span>}
        </div>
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
          error={alert} finish={() => void save(desktopSetup.finish)} />}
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
  const detecting = !environment && !failure;
  return <>
    <PageHeader title="检查运行环境" description={`${username}，这里列出这台电脑上检测到的命令行工具。检测结果不代表已登录。`} />
    <PageSection>
      {detecting && <p role="status">正在检测 Node.js 和 Agent CLI…</p>}
      {failure && <p className="desktop-setup-error" role="alert">{failure}</p>}
      {environment && <ul className="desktop-setup-tools">
        {[{ cli: "node", label: "Node.js", present: Boolean(environment.nodePath) }, ...environment.clis].map(tool =>
          <li key={tool.cli}><span>{tool.label}</span>
            <Badge tone={tool.present ? "success" : "neutral"}>{tool.present ? "已检测到" : "未检测到"}</Badge>
          </li>)}
      </ul>}
      {error}
      <ButtonGroup>
        <UiButton disabled={saving} onClick={finish}>跳过初始化</UiButton>
        <UiButton disabled={saving || detecting} onClick={() => {
          setFailure(""); setEnvironment(undefined); setAttempt(n => n + 1);
        }}>重新检测</UiButton>
        <UiButton variant="primary" disabled={saving || !environment} onClick={finish}>完成初始化</UiButton>
      </ButtonGroup>
    </PageSection>
  </>;
}
