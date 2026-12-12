import type { Inheritance, Member } from "../types";

// Use only the frozen board projection, not current chats or shared directories.
export function VersionInheritance({ entry, members }: { entry?: Inheritance; members: Member[] }) {
  if (!entry) return null;
  const member = (id: string) => members.find(m => m.id === id)?.displayName ?? "原成员不可用";
  const list = (items: string[]) => items.length
    ? <ul>{items.map((item, i) => <li key={i}>{item}</li>)}</ul>
    : "未提供";
  return (
    <section className="version-inheritance" aria-label="版本移交">
      <h3>版本移交</h3>
      <strong>移交来源 · {entry.sourceName}</strong>
      <dl>
        <dt>已确认决策</dt><dd>{list(entry.decisions)}</dd>
        <dt>未决事项</dt><dd>{list(entry.openIssues)}</dd>
        <dt>后续待办</dt><dd>{list(entry.nextSteps)}</dd>
        <dt>A2A 交接</dt>
        <dd>{entry.handoffs.length ? <ul>
          {entry.handoffs.map((card, index) => (
            <li key={index}><strong>{member(card.sourceMemberId)} → {member(card.targetMemberId)}</strong>
              <p>{card.objective}</p>
            </li>
          ))}
        </ul> : "未提供"}</dd>
      </dl>
    </section>
  );
}
