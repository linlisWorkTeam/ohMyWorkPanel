import { useState } from "react";
import { Icon } from "../components/ui";

export function MessageReferences({ values }: { values: string[] }) {
  const [feedback, setFeedback] = useState<{ value: string; copied: boolean } | null>(null);

  async function copy(value: string) {
    try {
      await navigator.clipboard.writeText(value);
      setFeedback({ value, copied: true });
    } catch {
      setFeedback({ value, copied: false });
    }
  }

  return !values.length ? null : <details className="messageRefs" onToggle={() => setFeedback(null)}>
    <summary>路径与校验值（{values.length}）</summary>
    {values.map(value => {
      const current = feedback?.value === value ? feedback : null;
      const kind = /^[a-fA-F0-9]{64}$/.test(value) ? " SHA-256" : "完整路径";
      return <button type="button" key={value} onClick={() => void copy(value)}>
        <span role="status">
          <Icon name={current?.copied ? "check" : "copy"} size={14} />
          {current?.copied === false ? "复制失败，请手动选择" : (current ? "已复制" : "复制") + kind}
        </span>
        <code>{value}</code>
      </button>;
    })}
  </details>;
}
