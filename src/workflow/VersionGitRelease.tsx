import { useState } from "react";
import { api } from "../api";
import { FormField, UiButton } from "../components/ui";
import type { GitReleaseMode, GitReleasePreview, GitReleaseReceipt, ProjectVersion, VersionGitBinding } from "../types";

interface Props {
  version: ProjectVersion;
  binding?: VersionGitBinding;
  receipt?: GitReleaseReceipt;
  canManage: boolean;
  mayRelease: boolean;
  blocked: boolean;
  run: (key: string, work: () => Promise<void>, report: (message: string) => void) => Promise<void>;
}

// Confirmation always sends the opaque preview ID. These checks guard the displayed
// scope, while the backend revalidates the real repository and the accepted report.
function matchesScope(data: GitReleasePreview, id: string, mode: GitReleaseMode, binding: VersionGitBinding) {
  if (!data.previewId || data.versionId !== id || data.mode !== mode || !data.workspacePath || !data.message) return false;
  if (mode === "panel") return !data.branch && !data.head && !data.files.length;
  return data.files.length > 0 && data.branch && data.head === binding.sha &&
    (binding.kind !== "branch" || binding.value === data.branch);
}

function Summary({ preview, name }: { preview: GitReleasePreview; name: string }) {
  const commit = preview.mode === "commit";
  return <>
    <strong>发布预览 · {name}</strong>
    <dl>
      <dt>工作区</dt><dd><code>{preview.workspacePath}</code></dd>
      {commit && <>
        <dt>本地分支</dt><dd><code>{preview.branch}</code></dd>
        <dt>提交基线</dt><dd><code>{preview.head}</code></dd>
      </>}
      <dt>{commit ? "提交标题" : "说明"}</dt><dd>{preview.message}</dd>
    </dl>
    {commit ? <>
      <strong>全部暂存文件 · {preview.files.length} 项</strong>
      <ul>{preview.files.map((path, index) => <li key={index}><code>{path}</code></li>)}</ul>
      <p className="report-notice">共享工作区的暂存区可能包含其他项目的修改。请核对全部文件。未暂存内容不会提交，也不会推送到远端。</p>
    </> : <p className="report-notice">本次仅在面板记录发布，不会提交或推送代码。</p>}
    <p>发布后，{name} 将永久锁定。下一版本需要手动创建。</p>
  </>;
}

export function VersionGitRelease({ version, binding, receipt, canManage, mayRelease, blocked, run }: Props) {
  const [mode, setMode] = useState<GitReleaseMode>("commit");
  const [preview, setPreview] = useState<GitReleasePreview | null>(null);
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState("");
  const pending = receipt?.status === "pending";
  const released = receipt?.status === "released" && version.status === "released";
  const canPreview = mayRelease && binding && (!receipt || receipt.status === "failed");
  const disabled = checking || blocked;

  const reset = () => {
    setPreview(null);
    setError("");
  };

  const inspect = async () => {
    if (!canPreview || disabled) return;
    reset();
    setChecking(true);
    try {
      const data = await api.previewGitRelease(version.id, mode);
      if (!matchesScope(data, version.id, mode, binding)) {
        throw new Error("发布预览与当前版本或 Git 关联不符，请刷新进度后重试。");
      }
      setPreview(data);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setChecking(false);
    }
  };

  const submit = () => {
    if (disabled || !canManage || (!pending && !(canPreview && preview))) return;
    reset();
    void run("git-release", async () => {
      if (pending) await api.recoverGitRelease(version.id);
      else if (preview) await api.confirmGitRelease(version.id, preview.previewId);
    }, setError);
  };

  return (
    <section className="version-git-release" aria-label="Git 发布">
      <h4>Git 发布</h4>
      {released && (receipt.mode === "panel" ? <strong>已发布 · 仅面板记录</strong> : <>
        <strong>已发布 · 本地提交</strong>
        <dl>
          <dt>本地分支</dt><dd><code>{receipt.branch}</code></dd>
          <dt>提交号</dt><dd><code>{receipt.commit}</code></dd>
        </dl>
      </>)}
      {pending && <>
        <strong>提交结果待核对</strong>
        {receipt.branch && <p>原本地分支 <code>{receipt.branch}</code></p>}
        <p>核对时如确认已提交，将补记发布并永久锁定版本，不会重复提交。</p>
      </>}
      {receipt?.status === "failed" && <strong>上次发布失败</strong>}
      {receipt?.reason && <p className="report-notice">{receipt.reason}</p>}
      {pending && canManage && <UiButton type="button" disabled={blocked} onClick={submit}>核对提交</UiButton>}
      {canPreview && <>
        <div className="version-reference">
          <FormField label="发布方式">
            <select value={mode} disabled={disabled} onChange={event => {
              reset();
              setMode(event.target.value as GitReleaseMode);
            }}>
              <option value="commit">本地提交</option>
              <option value="panel">仅面板记录</option>
            </select>
          </FormField>
          <UiButton type="button" disabled={disabled} onClick={() => void inspect()}>
            {checking ? "正在预览…" : "预览发布"}
          </UiButton>
        </div>
        {preview && <>
          <Summary preview={preview} name={version.name} />
          <div className="version-actions">
            <UiButton type="button" disabled={disabled} onClick={reset}>取消预览</UiButton>
            <UiButton type="button" variant="primary" disabled={disabled} onClick={submit}>
              {mode === "commit" ? "确认提交并发布" : "确认仅记录发布"}
            </UiButton>
          </div>
        </>}
      </>}
      {error && <p role="alert">{error}</p>}
    </section>
  );
}
