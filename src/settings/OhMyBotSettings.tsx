import { useEffect, useRef, useState, type FormEvent } from "react";
import { api } from "../api";
import { Badge, ButtonGroup, FormField, PageSection, UiButton } from "../components/ui";
import {
  normalizeBotDraft,
  validateBotDraft,
  verifyOhMyBotProbe,
  type OhMyBotDraft,
  type OhMyBotProfile,
  type OhMyBotReceipt,
} from "./ohMyBotChannel";
import { OhMyBotLabActions } from "./OhMyBotLabActions";
import "./ohMyBotSettings.css";

const emptyDraft: OhMyBotDraft = { displayName: "", avatar: "", persona: "" };
const readError = (error: unknown) => error instanceof Error ? error.message : String(error);

export function OhMyBotSettings() {
  const [profile, setProfile] = useState<OhMyBotProfile | null>(null);
  const [draft, setDraft] = useState<OhMyBotDraft>(emptyDraft);
  const [groupId, setGroupId] = useState("");
  const [busy, setBusy] = useState<"save" | "probe" | null>(null);
  const [saved, setSaved] = useState(false);
  const [loadError, setLoadError] = useState("");
  const [saveError, setSaveError] = useState("");
  const [probeError, setProbeError] = useState("");
  const pending = useRef(new Map<string, string>());
  const [receipt, setReceipt] = useState<OhMyBotReceipt | null>(null);

  useEffect(() => {
    const abort = new AbortController();
    void api.getOhMyBot(abort.signal).then((value) => {
      if (!value || abort.signal.aborted) return;
      setProfile(value);
      setDraft(normalizeBotDraft(value));
      setGroupId(value.groups[0]?.id ?? "");
    }).catch((error: unknown) => {
      if (!abort.signal.aborted) setLoadError(readError(error));
    });
    return () => abort.abort();
  }, []);

  if (loadError) {
    return <PageSection title="ohMyBot"><p role="alert">无法读取设置：{loadError}</p></PageSection>;
  }
  if (!profile) return null;

  const update = (patch: Partial<OhMyBotDraft>) => {
    setDraft({ ...draft, ...patch });
    setSaved(false);
    setSaveError("");
  };
  const save = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    const value = normalizeBotDraft(draft);
    const problem = validateBotDraft(value);
    if (problem) return setSaveError(problem);
    setBusy("save");
    setSaved(false);
    setSaveError("");
    try {
      const next = await api.saveOhMyBot(value);
      setProfile(next);
      setDraft(normalizeBotDraft(next));
      if (!next.groups.some((group) => group.id === groupId)) {
        setGroupId(next.groups[0]?.id ?? "");
        pending.current.delete(groupId);
      }
      setSaved(true);
    } catch (error) {
      setSaveError(readError(error));
    } finally {
      setBusy(null);
    }
  };
  const probe = async () => {
    if (!groupId || busy) return;
    setBusy("probe");
    setReceipt(null);
    setProbeError("");
    try {
      const requestId = pending.current.get(groupId) ?? crypto.randomUUID();
      pending.current.set(groupId, requestId);
      setReceipt(await verifyOhMyBotProbe(api, profile, groupId, requestId));
      pending.current.delete(groupId);
    } catch (error) {
      setProbeError(readError(error));
    } finally {
      setBusy(null);
    }
  };

  return (
    <PageSection title="ohMyBot" description="当前 WorkPanel 实例的跨群协作身份。可访问指定测试群，不是群成员，也不拥有管理员或发布权限。">
      <div className="ohmybot-summary">
        <span className="ohmybot-avatar" aria-hidden>{profile.avatar}</span>
        <strong>{profile.displayName}</strong>
        <Badge tone="accent">实例身份</Badge>
      </div>
      <form className="settings-form ohmybot-form" onSubmit={save}>
        <div className="ohmybot-fields">
          <FormField label="显示名称" required>
            <input value={draft.displayName} required disabled={busy !== null}
              onChange={(e) => update({ displayName: e.target.value })} />
          </FormField>
          <FormField label="头像" hint="使用表情或缩写，最多 8 个字符。" required>
            <input value={draft.avatar} required disabled={busy !== null}
              onChange={(e) => update({ avatar: e.target.value })} />
          </FormField>
        </div>
        <FormField label="角色说明" hint="描述它如何与你协作。角色说明不改变权限。">
          <textarea rows={3} value={draft.persona} disabled={busy !== null}
            onChange={(e) => update({ persona: e.target.value })} />
        </FormField>
        <ButtonGroup align="start">
          <UiButton type="submit" variant="primary" disabled={busy !== null}>
            {busy === "save" ? "正在保存…" : "保存身份设置"}
          </UiButton>
          {saved && <span className="settings-hint" role="status">已保存。</span>}
        </ButtonGroup>
        {saveError && <p className="ohmybot-error" role="alert">{saveError}</p>}
      </form>
      <div className="ohmybot-channel">
        <h3>测试通道</h3>
        <p className="settings-hint">发送一条测试探针并读回回执，不会发送群聊消息，也不会启动评测。</p>
        {profile.groups.length > 0 ? (
          <>
            <FormField label="选择测试群">
              <select value={groupId} disabled={busy !== null} onChange={(e) => {
                setGroupId(e.target.value);
                setReceipt(null);
                setProbeError("");
              }}>
                {profile.groups.map((group) => <option key={group.id} value={group.id}>{group.name}</option>)}
              </select>
            </FormField>
            <ButtonGroup align="start">
              <UiButton type="button" disabled={busy !== null || !groupId} onClick={() => void probe()}>
                {busy === "probe" ? "正在验证…" : pending.current.has(groupId) ? "重试同一条探针" : "发送并验证回执"}
              </UiButton>
            </ButtonGroup>
          </>
        ) : <p className="settings-hint">暂无可访问的测试群。</p>}
        {probeError && <p className="ohmybot-error" role="alert">{probeError}</p>}
        {receipt && (
          <div className="ohmybot-receipt" role="status">
            <Badge tone="success">回执已验证</Badge>
            <p>{receipt.displayName} · {profile.groups.find((group) => group.id === receipt.groupId)?.name}</p>
            <p>{receipt.message}</p>
            <small>请求 ID：<code>{receipt.requestId}</code></small>
          </div>
        )}
      </div>
      <OhMyBotLabActions profile={profile} groupId={groupId} onGroupCreated={(id, name) => {
        setProfile((value) => value && ({
          ...value, groups: value.groups.some((group) => group.id === id)
            ? value.groups : [...value.groups, { id, name }],
        }));
        setGroupId(id);
        setReceipt(null);
        setProbeError("");
      }} />
    </PageSection>
  );
}
