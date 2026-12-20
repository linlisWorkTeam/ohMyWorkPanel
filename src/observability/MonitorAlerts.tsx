import { useEffect, useState } from "react";
import { api } from "../api";
import { ButtonGroup, FormField, Icon, UiButton } from "../components/ui";
import { alertNames, fields, keys, labels, parseLimits, type AlertReport, type Fields, type Limits } from "./alerts";
import { TriggerValues } from "./HostResources";
import { pollMonitor, type HostMetrics } from "./report";

function Editor({ current, close }: { current: Limits; close: (reload: boolean) => void }) {
  const [expected] = useState(current);
  const [draft, setDraft] = useState<Fields>(() => fields(expected));
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const limits = parseLimits(draft);
  async function save() {
    if (!limits || busy) return;
    setBusy(true);
    try {
      await api.saveMonitorLimits({ expected, limits });
      close(true);
    } catch {
      setFailed(true);
      setBusy(false);
    }
  }
  return <>
    <div className="report-query">
      {keys.map(key => <FormField key={key} label={labels[key]}>
        <input inputMode={key === "usdMicros" ? "decimal" : "numeric"} value={draft[key]} disabled={busy}
          onChange={e => setDraft({ ...draft, [key]: e.target.value })} />
      </FormField>)}
    </div>
    {!limits && <p role="alert">百分比请输入 1 至 100 的整数，网络和 Token 请输入正整数。费用请输入正数，最多六位小数。网络与费用上限为 100 万，Token 上限为 1 万亿。</p>}
    {failed && <p role="alert">未能保存，配置可能已有变化。请重新读取并核对。</p>}
    <ButtonGroup align="start">
      <UiButton variant="primary" disabled={busy || !limits || failed} onClick={() => void save()}>保存阈值</UiButton>
      <UiButton disabled={busy} onClick={() => close(failed)}>{failed ? "重新读取" : "取消修改"}</UiButton>
    </ButtonGroup>
  </>;
}

export function MonitorAlerts({ data, setData, sample }: {
  sample: HostMetrics | null | undefined;
  data: AlertReport | null | undefined;
  setData: (data: AlertReport | null | undefined) => void;
}) {
  const [editing, setEditing] = useState(false);
  const [revision, refresh] = useState(0);
  useEffect(() => pollMonitor(api.getMonitorAlerts, setData), [revision, setData]);
  function close(reload: boolean) {
    setEditing(false);
    if (reload) {
      setData(undefined);
      refresh(n => n + 1);
    }
  }
  return <section aria-label="监控告警" className="host-resources monitor-alerts">
    <div className="report-heading">
      <h3><Icon name="notice" />监控告警</h3>
      {data && !editing && <UiButton onClick={() => setEditing(true)}>查看和修改阈值</UiButton>}
    </div>
    {data ? <>
      {data.active.length > 0
        ? <strong role="alert"><Icon name="warning" size={16} />{data.active.map(k => alertNames[k]).join("、")}已达到提醒阈值</strong>
        : <strong>已知数据未触发告警</strong>}
      <TriggerValues report={data} sample={sample} />
      <p className="usage-note"><b>近 24 小时任务用量</b> · 已上报 {data.knownTokens ?? "未知"} Token · 估算费用
        {data.knownUsdMicros == null ? "未知" : " $" + (data.knownUsdMicros / 1e6).toFixed(6)}。
        {data.unknownRuns} 次用量未知，{data.incompleteCosts} 次费用不完整。</p>
      {data.missing.length > 0 && <p>未采集到{data.missing.map(k => alertNames[k]).join("、")}，本次不判断。</p>}
      <small>达到平台阈值只会提醒。Goal 单独设置的预算仍然生效。</small>
      {editing && <Editor current={data.limits} close={close} />}
    </> : <p>{data === null ? "暂时无法读取告警，稍后自动重试。" : "正在核对阈值…"}</p>}
  </section>;
}
