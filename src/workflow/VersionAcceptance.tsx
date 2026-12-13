import { useState } from "react";
import { api } from "../api";
import { FormField, UiButton } from "../components/ui";
import { VersionGitRelease } from "./VersionGitRelease";
import type { Acceptance, GitReleaseReceipt, Member, ProjectVersion, VersionAcceptanceInput, VersionEvidence, VersionGitBinding, VersionReport } from "../types";

const labels: Record<Acceptance["status"], string> = {
  checking: "管理员预验收中",
  blocked: "预验收未通过",
  pending: "预验收通过，等待用户终验",
  approved: "用户终验通过",
  rejected: "用户已驳回",
  stale: "报告已过期",
};

export function Entries({ items, empty = "未提供" }: { items: string[]; empty?: string }) {
  return items.length ? <ul>{items.map((line, i) => <li key={i}>{line}</li>)}</ul> : <span>{empty}</span>;
}

function Sources({ title, data }: { title: string; data: VersionEvidence }) {
  return (
    <section aria-label={title} className="report-sources">
      <h4>{title}</h4>
      <dl>
        <dt>文件</dt><dd><Entries items={data.files} /></dd>
        <dt>Diff</dt><dd>{data.diffs} 份</dd>
        <dt>测试</dt><dd><Entries items={data.tests} /></dd>
        <dt>交付物</dt><dd><Entries items={data.artifacts} /></dd>
      </dl>
    </section>
  );
}

export function Report({ report }: { report: VersionReport }) {
  const { roadmap, requirements, completed, runs, elapsedMs, missingElapsed, tokens, missingTokens } = report;
  return <>
    <h4>版本交付报告 · {roadmap.name}</h4>
    <div className="report-summary">
      <span>需求完成 {completed} / {requirements}</span>
      <span>共运行 {runs} 次</span>
      <span>已知耗时 {elapsedMs == null ? "未提供" : `${elapsedMs} 毫秒`} · {missingElapsed} 次未提供</span>
      <span>已知 Token {tokens ?? "未提供"} · {missingTokens} 次未提供</span>
    </div>
    {report.truncated && <p className="report-notice">报告内容已截断，请结合运行记录核对。</p>}
    <details>
      <summary>报告中的路线图和 Wave</summary>
      <dl>
        <dt>一句话</dt><dd>{roadmap.oneLiner || "未提供"}</dd>
        <dt>What</dt><dd>{roadmap.what || "未提供"}</dd>
        <dt>Who</dt><dd>{roadmap.who || "未提供"}</dd>
        <dt>How</dt><dd>{roadmap.how || "未提供"}</dd>
      </dl>
      {!!report.waves.length && <ol>{report.waves.map(wave => (
        <li key={wave.idx}>
          <strong>{wave.title} · {wave.status === "done" ? "已完成" : wave.status}</strong>
          {wave.summary && <p>{wave.summary}</p>}
        </li>
      ))}</ol>}
    </details>
    <details>
      <summary>交付证据</summary>
      <div className="report-columns">
        <Sources title="执行器采集" data={report.adapter} />
        <Sources title="Agent 自报" data={report.reported} />
      </div>
    </details>
  </>;
}

type Props = {
  version: ProjectVersion;
  record?: Acceptance;
  binding?: VersionGitBinding;
  workspacePath?: string;
  receipt?: GitReleaseReceipt;
  members: Member[];
  canManage: boolean;
  complete: boolean;
  senderMemberId: string | null;
  busy: boolean;
  dirty: boolean;
  run: (key: string, work: () => Promise<void>, report?: (message: string) => void) => Promise<void>;
};

export function VersionAcceptance({
  version, record, binding, receipt, workspacePath, members, canManage, senderMemberId, complete, busy, dirty, run,
}: Props) {
  const [rejecting, setRejecting] = useState(false);
  const [reason, setReason] = useState("");
  const [releasing, setReleasing] = useState(false);
  const [error, setError] = useState("");
  const eligible = version.status === "awaiting_acceptance" || version.status === "awaiting_release";
  const publication = receipt?.versionId === version.id ? receipt : undefined;
  if (!record && !eligible && !publication) return null;
  const memberName = (id: string) => members.find(m => m.id === id)?.displayName ?? "未知成员";
  const blocked = busy || dirty;
  const authorized = canManage && eligible && complete && (!record || (record.versionId === version.id && !!record.reportId));
  const mayDecide = authorized && !!senderMemberId;
  const mayRelease = authorized && version.status === "awaiting_release" && record?.status === "approved" && !!record.decidedBy;
  const mayRecheck = !record || ["blocked", "rejected", "stale"].includes(record.status);
  const rejection = reason.trim();

  const decide = (action: VersionAcceptanceInput["action"]) => {
    if (!mayDecide || blocked || !senderMemberId) return;
    void run("acceptance", async () => {
      await api.decideVersionAcceptance(version.id, {
        action, senderMemberId,
        ...(record ? { reportId: record.reportId } : {}),
        ...(action === "reject" ? { reason: rejection } : {}),
      });
      setError("");
    }, setError);
  };

  return (
    <section className="version-acceptance" aria-label="版本验收">
      <h3>版本验收</h3>
      <strong role="status">{record ? labels[record.status] : "尚无预验收报告"}</strong>
      {record ? <>
        <p>预验收 · {memberName(record.adminMemberId)}{record.decidedBy && ` / 终验 · ${memberName(record.decidedBy)}`}</p>
        {record.reason && <p className="report-reason">{record.reason}</p>}
        <Report report={record.report} />
        <dl>
          <dt>交付问题</dt><dd><Entries items={record.report.problems} empty="未记录" /></dd>
          <dt>预验收问题</dt><dd><Entries items={record.issues} empty="未记录" /></dd>
          <dt>风险</dt><dd><Entries items={record.risks} empty="未记录" /></dd>
        </dl>
      </> : <p>发布前需由管理员 Agent 预验收，再由用户确认。</p>}
      {error && <p role="alert">{error}</p>}
      {canManage && eligible && <>
        {!complete && <p className="report-notice">请先完成当前版本所有 Wave 的验收。</p>}
        {dirty && <p className="report-notice">请先保存路线图修改，再核对最新报告。</p>}
        {!senderMemberId && !mayRelease && <p>请先将当前账号加入本群，才能参与版本验收。</p>}
        {mayDecide && mayRecheck && <>
          {record && <p>需要补充任务时可返回协作。准备好后重新预验收，已完成的 Wave 会保留。</p>}
          <UiButton type="button" disabled={blocked} onClick={() => decide("recheck")}>
            {record ? "重新预验收" : "发起预验收"}
          </UiButton>
        </>}
        {mayDecide && version.status === "awaiting_acceptance" && record?.status === "pending" && <>
          <p>请核对交付内容、问题与风险。终验通过后仍需单独发布。</p>
          {rejecting ? <>
            <FormField label="驳回原因" hint="请填写 1 至 2000 个字符">
              <textarea rows={3} value={reason} disabled={blocked} onChange={event => setReason(event.target.value)} />
            </FormField>
            <div className="version-actions">
              <UiButton type="button" disabled={busy} onClick={() => setRejecting(false)}>取消</UiButton>
              <UiButton type="button" variant="danger" disabled={blocked || !rejection || [...rejection].length > 2000}
                onClick={() => decide("reject")}>确认驳回</UiButton>
            </div>
          </> : (
            <div className="version-actions">
              <UiButton type="button" variant="primary" disabled={blocked} onClick={() => decide("approve")}>通过终验</UiButton>
              <UiButton type="button" disabled={blocked} onClick={() => setRejecting(true)}>驳回终验</UiButton>
            </div>
          )}
        </>}
        {mayRelease && !binding && publication?.status !== "pending" && (releasing ? (
          <div className="version-release" role="group" aria-label="发布确认">
            <p>发布后，{version.name} 将永久锁定。历史保留，下一版本需要手动创建。本操作只记录发布状态。</p>
            <UiButton type="button" disabled={busy} onClick={() => setReleasing(false)}>取消</UiButton>
            <UiButton type="button" variant="primary" disabled={blocked}
              onClick={() => void run("release", async () => { await api.releaseVersion(version.id); }, setError)}>
              确认发布
            </UiButton>
          </div>
        ) : (
          <UiButton type="button" disabled={blocked} onClick={() => setReleasing(true)}>标记已发布</UiButton>
        ))}
      </>}
      {(publication || (mayRelease && binding)) && (
        <VersionGitRelease key={JSON.stringify([dirty, publication])}
          version={version} binding={binding} receipt={publication} workspacePath={workspacePath} canManage={canManage}
          mayRelease={mayRelease} blocked={blocked} run={run} />
      )}
    </section>
  );
}
