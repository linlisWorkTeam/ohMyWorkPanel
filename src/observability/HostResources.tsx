import { useEffect, useState } from "react";
import { api } from "../api";
import { pollMonitor, type Capacity, type HostMetrics } from "./report";

function bytes(value: number) {
  const units = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
  let index = 0;
  while (value >= 1024 && index < units.length - 1) {
    value /= 1024;
    index++;
  }
  return value.toFixed(index ? 1 : 0) + " " + units[index];
}

function Space({ label, value }: { label: string; value: Capacity | null }) {
  return <div>
    <dt>{label}</dt>
    <dd>{value ? (100 * (1 - value.available / value.total)).toFixed(1) + "%" : "未提供"}</dd>
    {value && <small>可用 {bytes(value.available)} / 共 {bytes(value.total)}</small>}
  </div>;
}

function speed(value: number | null) {
  return value == null ? "未提供" : bytes(value) + "/s";
}

export function HostResources() {
  const [sample, setSample] = useState<HostMetrics | null>();
  useEffect(() => pollMonitor(api.getHostMetrics, setSample), []);

  return <section aria-label="面板主机" className="host-resources">
    <h3>面板主机</h3>
    {sample ? <>
      <small>采样于 {new Date(sample.ts).toLocaleTimeString()} · 每 20 秒更新 · 数据盘为面板数据所在卷</small>
      <dl className="report-summary">
        <div><dt>CPU 使用率</dt><dd>{sample.cpuPct == null ? "未提供" : sample.cpuPct.toFixed(1) + "%"}</dd></div>
        <Space label="内存使用率" value={sample.memory} />
        <Space label="数据盘使用率" value={sample.disk} />
        <div><dt>网络接收</dt><dd>{speed(sample.receivedPerSec)}</dd></div>
        <div><dt>网络发送</dt><dd>{speed(sample.sentPerSec)}</dd></div>
      </dl>
    </> : <p>{sample === null ? "主机数据暂时不可用，稍后自动重试。" : "正在采样…"}</p>}
  </section>;
}
