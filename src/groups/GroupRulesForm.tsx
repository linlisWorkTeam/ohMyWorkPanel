import { dispatchableMember } from "../members/memberForm";
import { useState } from "react";
import { api } from "../api";
import { ButtonGroup, FormField, UiButton } from "../components/ui";
import type { GroupRules, ReviewRule } from "../types";
import { ruleInput, ruleProblem } from "./groupRules";
import type { GroupRulesProps } from "./GroupRulesView";
import "./groupRules.css";

export default function GroupRulesForm({ initial, group, members, onSaved }: GroupRulesProps & { initial: GroupRules }) {
  const [rules, setRules] = useState(initial);
  const [persisted, setPersisted] = useState(initial);
  const [conflicts, setConflicts] = useState(initial.conflictKeywords.join("\n"));
  const [saved, setSaved] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const { announcement, reviewRules, notice } = rules;
  const canEdit = rules.canEdit && !group.archived;
  const project = group.groupKind !== "chat";
  const agents = members.filter(m => dispatchableMember(m) && !m.systemLocked && (m.kind === "agent" || m.kind === "chatbot"));
  const eligible = new Set(agents.map(m => m.id));
  const input = ruleInput(group.id, announcement, reviewRules, conflicts);
  // Allow announcement-only edits when a previously selected reviewer is no longer available.
  const baseline = ruleInput(group.id, announcement, persisted.reviewRules, persisted.conflictKeywords.join("\n"));
  const problem = JSON.stringify(input) === JSON.stringify(baseline) ? null : ruleProblem(input, eligible);

  const setReviews = (reviewRules: ReviewRule[]) => {
    setSaved(false);
    setRules({ ...rules, reviewRules });
  };
  const patch = (index: number, changes: Partial<ReviewRule>) => {
    setReviews(reviewRules.map((rule, i) => index === i ? { ...rule, ...changes } : rule));
  };
  const move = (index: number, offset: number) => {
    const next = [...reviewRules];
    next.splice(index + offset, 0, next.splice(index, 1)[0]);
    setReviews(next);
  };

  const save = async () => {
    if (busy || !canEdit || problem) return;
    setError("");
    setBusy(true);
    try {
      const result = await api.setGroupRules(input);
      if (result.groupId !== group.id) throw new Error("群已变更，请重新加载规则。");
      setRules(result);
      setPersisted(result);
      setConflicts(result.conflictKeywords.join("\n"));
      setSaved(true);
      onSaved(result.groupId, result.announcement);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  };

  const memberField = (label: string, value: string, change: (id: string) => void) => (
    <FormField label={label}>
      <select value={value} onChange={event => change(event.target.value)}>
        <option value="">请选择{label}</option>
        {value && !eligible.has(value) && <option value={value} disabled>成员已不可用</option>}
        {agents.map(m => <option key={m.id} value={m.id}>{m.displayName}</option>)}
      </select>
    </FormField>
  );

  return (
    <>
      {group.archived ? <p>群已归档，恢复后可修改。</p> : !canEdit && <p>仅群创建者可修改规则。</p>}
      {project && <p>规则仅用于本群。任务开始时读取规则，已运行的任务不受修改影响。结构化规则优先于群公告。</p>}
      <fieldset role="presentation" disabled={busy || !canEdit} onChange={() => setSaved(false)}>
        <FormField label="群公告">
          <textarea rows={4} value={announcement} placeholder="描述本群所有 Agent 应遵循的要求"
            onChange={event => setRules({ ...rules, announcement: event.target.value })} />
        </FormField>
        {project && <>
          <FormField label="冲突关键词" hint="每行一个。指令命中任意关键词时暂停任务，等待人工决定。">
            <textarea rows={2} value={conflicts} onChange={event => setConflicts(event.target.value)} />
          </FormField>
          <h3>自动审查</h3>
          <p>从上到下采用第一条匹配的规则。审查人是执行者本人或不可用时，转交人工审查。</p>
          {!reviewRules.length && <p>尚未设置审查规则。</p>}
          {reviewRules.map((rule, index) => (
            <fieldset key={index} className="group-rule">
              <legend>审查规则 {index + 1}</legend>
              <FormField label="触发条件">
                <select value={rule.mode} onChange={event => patch(index, { mode: event.target.value as ReviewRule["mode"] })}>
                  <option value="all">全部任务</option>
                  <option value="agent">指定执行者</option>
                  <option value="keyword">指令包含关键词</option>
                </select>
              </FormField>
              {rule.mode === "agent" && memberField("执行者", rule.agentMemberId ?? "", id => patch(index, { agentMemberId: id }))}
              {rule.mode === "keyword" && (
                <FormField label="指令关键词">
                  <input value={rule.keyword ?? ""} onChange={event => patch(index, { keyword: event.target.value })} />
                </FormField>
              )}
              {memberField("审查人", rule.reviewerMemberId, id => patch(index, { reviewerMemberId: id }))}
              {canEdit && <ButtonGroup>
                <UiButton disabled={index === 0} onClick={() => move(index, -1)}>上移</UiButton>
                <UiButton disabled={index + 1 === reviewRules.length} onClick={() => move(index, 1)}>下移</UiButton>
                <UiButton onClick={() => setReviews(reviewRules.filter((_, i) => i !== index))}>删除</UiButton>
              </ButtonGroup>}
            </fieldset>
          ))}
          {canEdit && <UiButton onClick={() => setReviews([...reviewRules, { mode: "all", reviewerMemberId: "" }])}>
            添加审查规则
          </UiButton>}
        </>}
        {canEdit && problem && <p className="rule-problem">{problem}</p>}
        {canEdit && <UiButton variant="primary" onClick={save} disabled={!!problem}>
          {busy ? "正在保存…" : project ? "保存群规则" : "保存公告"}
        </UiButton>}
      </fieldset>
      {error && <p role="alert">{error}</p>}
      {saved && <p role="status">已保存{project ? "群规则" : "群公告"}。</p>}
      {notice && <p className="rule-notice">{notice}</p>}
    </>
  );
}
