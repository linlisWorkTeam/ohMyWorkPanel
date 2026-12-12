import { useState } from "react";
import { api } from "../api";
import { FormField, UiButton } from "../components/ui";
import type { ProjectVersion, VersionGitBinding, VersionGitPreview } from "../types";

const kindLabels = { tag: "标签", branch: "本地分支", commit: "提交号" };
type GitKind = VersionGitBinding["kind"];

function CommitSha({ sha }: { sha: string }) {
  const [status, setStatus] = useState("");
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(sha);
      setStatus("已复制");
    } catch {
      setStatus("请手动选中并复制提交号");
    }
  };
  return (
    <div className="version-commit">
      <code>{sha}</code>
      <UiButton type="button" size="sm" onClick={() => void copy()}>复制提交号</UiButton>
      <span role="status">{status}</span>
    </div>
  );
}

interface Props {
  version: ProjectVersion;
  binding?: VersionGitBinding;
  gitAvailable: boolean;
  canManage: boolean;
  busy: boolean;
  onSave: (binding: VersionGitPreview | null) => void;
}

// The parent keys this editor by version and workspace, including when returning
// to the same version. A delayed preview cannot authorize a different selection.
export default function VersionGitPanel({ version, binding, canManage, gitAvailable, busy, onSave }: Props) {
  const [kind, setKind] = useState<GitKind>("tag");
  const [value, setValue] = useState("");
  const [checking, setChecking] = useState(false);
  const [preview, setPreview] = useState<VersionGitPreview | null>(null);
  const [unlinking, setUnlinking] = useState(false);
  const [error, setError] = useState("");
  const legacy = !binding && (version.gitTag || version.gitSha);
  const locked = checking || busy;
  const reset = () => {
    setError("");
    setPreview(null);
    setUnlinking(false);
  };
  const inspect = async () => {
    reset();
    setChecking(true);
    try {
      const result = await api.previewVersionGit(version.id, kind, value.trim());
      if (!result.previewId || !result.sha) throw new Error("未取得有效预览，请重新检查引用。");
      setPreview(result);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setChecking(false);
    }
  };
  const save = (result: VersionGitPreview | null) => {
    reset();
    onSave(result);
  };

  return (
    <section className="version-git-panel" aria-label="Git 关联">
      <h3>Git 关联</h3>
      {binding ? <>
        <p>已关联{kindLabels[binding.kind]} {binding.kind !== "commit" && <code>{binding.value}</code>}</p>
        <CommitSha key={binding.sha} sha={binding.sha} />
      </> : legacy ? <>
        <p>旧记录，未经验证 <code>{version.gitTag}</code></p>
        {version.gitSha && <CommitSha sha={version.gitSha} />}
      </> : <p>未关联</p>}
      {canManage && <>
        <p>只记录引用和提交号，不写入 Git 仓库。</p>
        {(binding || legacy) && (unlinking ? (
          <div className="version-actions">
            <span>从 {version.name} 移除此关联？</span>
            <UiButton type="button" onClick={reset}>取消</UiButton>
            <UiButton type="button" disabled={busy} onClick={() => save(null)}>确认解绑</UiButton>
          </div>
        ) : (
          <UiButton type="button" disabled={locked} onClick={() => { reset(); setUnlinking(true); }}>解除关联</UiButton>
        ))}
        {gitAvailable && !unlinking && <>
          <div className="version-reference">
            <FormField label="引用类型">
              <select disabled={locked} value={kind} onChange={e => {
                reset();
                setKind(e.target.value as GitKind);
                setValue("");
              }}>
                {Object.entries(kindLabels).map(([key, label]) => <option key={key} value={key}>{label}</option>)}
              </select>
            </FormField>
            <FormField label="引用值">
              <input value={value} disabled={locked} spellCheck={false} autoCapitalize="none"
                placeholder={kind === "commit" ? "完整提交号" : kind === "tag" ? "例如 v1.0.0" : "例如 main"}
                onChange={e => { reset(); setValue(e.target.value); }} />
            </FormField>
            <UiButton type="button" disabled={locked || !value.trim()} onClick={() => void inspect()}>
              {checking ? "正在预览…" : "预览提交"}
            </UiButton>
          </div>
          {error && <p role="alert">{error}</p>}
          {preview && <div className="version-preview">
            <strong>{binding || legacy ? "替换为" : "关联到"}{kindLabels[preview.kind]} {preview.kind !== "commit" && preview.value}</strong>
            <CommitSha key={preview.sha} sha={preview.sha} />
            <UiButton type="button" disabled={locked} variant="primary" onClick={() => save(preview)}>确认关联</UiButton>
          </div>}
        </>}
      </>}
    </section>
  );
}
