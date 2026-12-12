import { useEffect, useRef, useState, type FormEvent } from "react";
import { Badge, ButtonGroup, FormField, UiButton } from "../components/ui";
import { desktopSetup, type ConfigPreview, type DesktopEnvironment } from "./desktopSetup";

const instructions: Record<string, [string, string]> = {
  codex: ["codex login", "按提示完成浏览器登录。面板使用原生登录需设置 OHMYWORKPANEL_CODEX_NATIVE_AUTH=1。"],
  claude: ["claude auth login", "打开授权页面，按终端提示完成 Claude 账号授权。"],
  opencode: ["opencode auth login", "选择模型提供商，按提示完成认证。"],
  cursor: ["agent login", "在浏览器中授权 Cursor 后返回终端。"],
  dsh: ["dsh web", "打开本机页面，在设置的模型选项中配置凭据。"],
};

export function CliSetup({ environment, disabled, installing, setInstalling, detect }: {
  environment: DesktopEnvironment; disabled: boolean; installing: string;
  setInstalling: (cli: string) => void; detect: () => void;
}) {
  const [guide, setGuide] = useState("");
  const [feedback, setFeedback] = useState("");
  const [failure, setFailure] = useState("");

  async function install(cli: string) {
    setFailure("");
    setInstalling(cli);
    try {
      await desktopSetup.install(cli);
      detect();
    } catch (error) {
      setFailure(error instanceof Error ? error.message : String(error));
    } finally {
      setInstalling("");
    }
  }

  async function copy(command: string) {
    try {
      await navigator.clipboard.writeText(command);
      setFeedback("登录命令已复制");
    } catch {
      setFeedback("剪贴板不可用，请手动复制上方命令。");
    }
  }

  return <>
    <ul className="desktop-setup-tools">
      <li><span>Node.js</span><Badge tone={environment.nodePath ? "success" : "neutral"}>
        {environment.nodePath ? "已检测到" : "未检测到"}
      </Badge></li>
      {environment.clis.map(({ cli, label, present }) => {
        const info = instructions[cli];
        return <li key={cli}>
          <span>{label}</span>
          <Badge tone={present ? "success" : "neutral"}>{present ? "已检测到" : "未检测到"}</Badge>
          {present && info && <UiButton aria-label={`${label} 登录指引`} aria-expanded={guide === cli}
            onClick={() => { setFeedback(""); setGuide(guide === cli ? "" : cli); }}>登录指引</UiButton>}
          {!present && <UiButton aria-label={`安装 ${label}`} disabled={disabled || !!installing}
            onClick={() => void install(cli)}>{installing === cli ? "安装中…" : "一键安装"}</UiButton>}
          {present && info && guide === cli && <div className="desktop-setup-guide">
            在本机终端执行 <code>{info[0]}</code>
            <p>{info[1]}完成后可重新检测工具路径。</p>
            <UiButton onClick={() => void copy(info[0])}>复制命令</UiButton>
            {feedback && <span role="status">{feedback}</span>}
          </div>}
        </li>;
      })}
    </ul>
    {environment.clis.some(tool => !tool.present) && <p className="desktop-setup-note">
      安装会联网并修改本机环境。Cursor 使用官方安装脚本，其他工具使用 npm 全局安装，需先安装 Node.js 和 npm。
    </p>}
    {installing && <p role="status">跳过初始化不会取消已经启动的安装。</p>}
    {failure && <p className="desktop-setup-error" role="alert">{failure}</p>}
  </>;
}

export function AgentSetup({ disabled, setConfigBusy }: {
  disabled: boolean; setConfigBusy: (busy: boolean) => void;
}) {
  const [preview, setPreview] = useState<ConfigPreview>();
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState("");
  const [notice, setNotice] = useState("");
  const fileInput = useRef<HTMLInputElement>(null);
  const [manual, setManual] = useState(false);

  useEffect(() => () => { void desktopSetup.cancel().catch(() => {}); }, []);

  async function perform(action: () => Promise<ConfigPreview | undefined>, success = "") {
    setPending(true);
    setConfigBusy(true);
    setFailure("");
    setNotice("");
    try {
      const next = await action();
      setPreview(next);
      setConfigBusy(Boolean(next));
      setNotice(success);
    } catch (error) {
      setPreview(undefined);
      setConfigBusy(false);
      setFailure(error instanceof Error ? error.message : String(error));
    } finally {
      setPending(false);
    }
  }

  function manualPreview(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const data = new FormData(form);
    const agent = { adapter: data.get("adapter"), apiKey: data.get("key"), model: data.get("model") };
    if (!String(agent.apiKey).trim()) return setFailure("请填写 API Key。");
    form.reset();
    void perform(() => desktopSetup.preview(JSON.stringify({ schemaVersion: 1, agents: [agent] })));
  }

  return <div className="desktop-setup-config">
    <strong>本地面板配置</strong>
    <p className="desktop-setup-note">密钥加密保存到预置群。仅导入模型和密钥，忽略地址、文件、安装指令及其他工具。不会改写 CLI 配置。</p>
    {preview ? <>
      <strong>确认以下更改</strong>
      <ul>{preview.changes.map(change => <li key={change.label}>
        {change.label} · {change.model || "沿用当前或默认模型"} · {change.replacesKey ? "写入或替换密钥" : "保留原密钥"}
      </li>)}</ul>
      {preview.changes.some(change => change.label === "Codex") && <p className="desktop-setup-note">
        Codex 沿用面板的服务地址，默认使用本机 18888 端口。原生登录模式下不会使用此密钥。
      </p>}
      <ButtonGroup>
        <UiButton disabled={pending || disabled} onClick={() => void perform(async () => {
          await desktopSetup.cancel(); return undefined;
        })}>取消预览</UiButton>
        <UiButton variant="primary" disabled={pending || disabled} onClick={() => void perform(async () => {
          await desktopSetup.confirm(preview.token); return undefined;
        }, "已保存到本地面板")}>确认保存</UiButton>
      </ButtonGroup>
    </> : <>
      <ButtonGroup>
        <UiButton disabled={pending || disabled} aria-expanded={manual}
          onClick={() => setManual(!manual)}>{manual ? "收起表单" : "配置 API Key"}</UiButton>
        <UiButton disabled={pending || disabled} onClick={() => fileInput.current?.click()}>导入配置</UiButton>
      </ButtonGroup>
      <input ref={fileInput} type="file" hidden accept=".json,application/json" aria-label="选择面板配置文件" onChange={event => {
        const file = event.currentTarget.files?.[0];
        event.currentTarget.value = "";
        if (!file) return;
        void perform(async () => {
          if (file.size > 1024 * 1024) throw new Error("配置文件不能超过 1 MiB。");
          return desktopSetup.preview(await file.text());
        });
      }} />
      {manual && <form onSubmit={manualPreview}>
        <FormField label="配置对象"><select name="adapter">
          <option value="codex">Codex</option>
          <option value="chatbot-deepseek">DeepSeek ChatBot</option>
          <option value="chatbot-opencode-go">OpenCode Go ChatBot</option>
        </select></FormField>
        <FormField label="API Key"><input type="password" name="key" autoComplete="off" required /></FormField>
        <FormField label="模型（可选）"><input name="model" /></FormField>
        <UiButton type="submit" disabled={pending || disabled}>预览设置</UiButton>
      </form>}
    </>}
    {pending && <p role="status">正在处理配置…</p>}
    {notice && <p role="status">{notice}</p>}
    {failure && <p className="desktop-setup-error" role="alert">{failure}</p>}
  </div>;
}
