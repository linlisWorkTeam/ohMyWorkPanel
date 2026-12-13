import { useEffect, useState } from "react";
import { api } from "../api";
import { UiButton } from "../components/ui";
import { alertNames, fields, labels, type AlertReport } from "../observability/alerts";
import { pollMonitor } from "../observability/report";
import { updateAlarms, type Alarm } from "./alarms";

export function useResourceNotices(enabled: boolean) {
  const [{ alarms, sample }, set] = useState<{ alarms: Alarm[]; sample?: AlertReport | null }>({ alarms: [] });
  useEffect(() => {
    if (!enabled) {
      set({ alarms: [] });
      return;
    }
    return pollMonitor(api.getMonitorAlerts, next =>
      set(prev => ({ alarms: updateAlarms(prev.alarms, next), sample: next })));
  }, [enabled]);

  function mark(metric?: Alarm["metric"]) {
    set(prev => ({ ...prev, alarms: prev.alarms.map(a =>
      a.visible && (!metric || a.metric === metric) ? { ...a, read: true } : a) }));
  }
  const visible = enabled ? alarms.filter(a => a.visible) : [];
  const count = visible.filter(a => !a.read).length;
  const panel = enabled && <section aria-label="平台资源告警">
    {sample === null && <p>暂时无法核对资源告警，将自动重试。</p>}
    {sample && visible.length > 0 && <>
      <strong>平台资源告警 · {count} 条未读</strong>
      <ol>
        {visible.map(({ metric, read }) => {
          const key = metric === "received" || metric === "sent" ? "networkMib" : metric;
          return <li key={metric} data-read={read}>
            <details>
              <summary>{alertNames[metric]}已达到提醒阈值</summary>
              <p>{labels[key]}阈值为 {fields(sample.limits)[key]}</p>
              {(key === "tokens" || key === "usdMicros") && <p>仅统计最近 24 小时创建的任务中已上报的用量。</p>}
            </details>
            {read ? <span>已读</span> :
              <UiButton onClick={() => mark(metric)}>标记告警已读</UiButton>}
          </li>;
        })}
      </ol>
    </>}
  </section>;
  return { count, mark, panel, alarms, sampled: enabled && !!sample };
}
