import { useContext, useEffect, useRef, useState, type FormEvent } from "react";
import { Badge, ButtonGroup, FormField, UiButton } from "../components/ui";
import { DesktopGuide, desktopSetup, type ConfigPreview, type DesktopEnvironment } from "./desktopSetup";

export function GuideNextStep({ onCreate }: { onCreate: () => void }) {
  const guide = useContext(DesktopGuide);
  if (!guide) return null;
  return <div className="desktop-guide-next">
    <span>用 @ 提及成员开始对话。{guide.access === "chat" ? "配置可用的 CLI 后即可创建项目群。" : "要在本地目录协作，请创建项目群。"}</span>
    {guide.access === "chat"
      ? <UiButton disabled={guide.saving} onClick={guide.resume}>继续配置</UiButton>
      : <UiButton onClick={onCreate}>创建项目群</UiButton>}
    {guide.error && <span role="alert">{guide.error}</span>}
  </div>;
}

const instructions: Record<string, [string, string]> = {
  codex: ["codex login", "按提示完成浏览器登录。未配置面板密钥时，确认已登录后将使用 Codex 原生登录。"],
  claude: ["claude auth login", "打开授权页面，按终端提示完成 Claude 账号授权。"],
  opencode: ["opencode auth login", "选择模型提供商，按提示完成认证。"],
  cursor: ["agent login", "在浏览器中授权 Cursor 后返回终端。"],
  dsh: ["dsh web", "打开本机页面，在设置的模型选项中配置凭据。"],
};

export function CliSetup({ environment, disabled, installing, setInstalling, setConfirming, detect }: {
  environment: DesktopEnvironment; disabled: boolean; installing: string;
  setInstalling: (cli: string) => void; setConfirming: (busy: boolean) => void; detect: () => void;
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

  async function confirmLogin(cli: string, confirmed: boolean) {
    setFailure("");
    setConfirming(true);
    try {
      await desktopSetup.setConfirmed(cli, confirmed);
      detect();
    } catch (error) {
      setFailure(error instanceof Error ? error.message : String(error));
    } finally {
      setConfirming(false);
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
        const confirmed = environment.confirmedClis.includes(cli);
        const hasKey = cli === "codex" && environment.codexKeySet;
        const available = present && (confirmed || hasKey);
        return <li key={cli}>
          <span>{label}</span>
          <Badge tone={available ? "success" : "neutral"}>
            {!present ? "未检测到" : hasKey ? "已配面板密钥" : confirmed ? "已确认登录" : "已检测到"}
          </Badge>
          {confirmed && <UiButton aria-label={`撤销 ${label} 登录确认`} disabled={disabled}
            onClick={() => void confirmLogin(cli, false)}>撤销确认</UiButton>}
          {present && info && <UiButton aria-label={`${label} 登录指引`} aria-expanded={guide === cli}
            onClick={() => { setFeedback(""); setGuide(guide === cli ? "" : cli); }}>登录指引</UiButton>}
          {!present && <UiButton aria-label={`安装 ${label}`} disabled={disabled}
            onClick={() => void install(cli)}>{installing === cli ? "安装中…" : "一键安装"}</UiButton>}
          {present && info && guide === cli && <div className="desktop-setup-guide">
            在本机终端执行 <code>{info[0]}</code>
            <p>{info[1]}请在终端验证登录成功后再确认。面板只记录你的确认，不验证账号。</p>
            <ButtonGroup>
              <UiButton onClick={() => void copy(info[0])}>复制命令</UiButton>
              {!confirmed && <UiButton aria-label={`确认 ${label} 已登录`} disabled={disabled}
                onClick={() => void confirmLogin(cli, true)}>确认已登录</UiButton>}
            </ButtonGroup>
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

export function AgentSetup({ disabled, setConfigBusy, detect }: {
  disabled: boolean; setConfigBusy: (busy: boolean) => void; detect: () => void;
}) {
  const [preview, setPreview] = useState<ConfigPreview>();
  const missingEndpoint = preview?.changes.some(change => change.replacesKey && !change.endpoint?.trim());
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
    <p className="desktop-setup-note">确认后，密钥将加密保存在本地面板。仅导入模型和密钥，忽略配置包中的地址、文件和安装指令。不会改写 CLI 配置。</p>
    {preview ? <>
      <strong>确认以下更改</strong>
      <ul>{preview.changes.map(change => <li key={change.label}>
        {change.label} · {change.model || "沿用当前或默认模型"} · {change.replacesKey ? "写入或替换密钥" : "保留原密钥"}
        {change.endpoint && <div>密钥发送地址 <code>{change.endpoint}</code></div>}
      </li>)}</ul>
      {missingEndpoint && <p className="desktop-setup-error" role="alert">缺少密钥发送地址，请取消预览并检查面板配置。</p>}
      {preview.changes.some(change => change.replacesKey) && <p className="desktop-setup-note">
        请核对每个服务地址。使用时，密钥只会发送到对应地址。请求失败后不会自动切换服务。
      </p>}
      <ButtonGroup>
        <UiButton disabled={pending || disabled} onClick={() => void perform(async () => {
          await desktopSetup.cancel(); return undefined;
        })}>取消预览</UiButton>
        <UiButton variant="primary" disabled={pending || disabled || missingEndpoint} onClick={() => void perform(async () => {
          await desktopSetup.confirm(preview.token);
          detect();
          return undefined;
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
