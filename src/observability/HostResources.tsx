import { Icon } from "../components/ui";
import { alertNames, type AlertReport, type Limits } from "./alerts";
import type { Capacity, HostMetrics } from "./report";

function bytes(value: number) {
  const units = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
  let index = 0;
  while (value >= 1024 && index < units.length - 1) {
    value /= 1024;
    index++;
  }
  return value.toFixed(index ? 1 : 0) + " " + units[index];
}

function percent(value: number | Capacity | null) {
  return typeof value === "number" ? value
    : value && value.total > 0 ? 100 * (1 - value.available / value.total) : null;
}

export function TriggerValues({ report, sample }: { report: AlertReport; sample?: HostMetrics | null }) {
  const hardware = report.active.filter(key => key !== "tokens" && key !== "usdMicros");
  if (!hardware.length) return null;
  return <div className="trigger-values">
    <small>{sample ? "最近采样 · " + new Date(sample.ts).toLocaleTimeString() : "暂未收到主机采样"}</small>
    {hardware.map(key => {
      if (key === "received" || key === "sent") {
        const rate = key === "received" ? sample?.receivedPerSec : sample?.sentPerSec;
        return <div key={key}>{alertNames[key]} {speed(rate ?? null)} · 阈值 {report.limits.networkMib} MiB/s</div>;
      }
      const value = key === "cpu" ? sample?.cpuPct : sample?.[key];
      const pct = percent(value ?? null);
      return <div key={key}>{alertNames[key]} {pct == null ? "未提供" : pct.toFixed(1) + "%"} · 阈值 {report.limits[key]}%{" "}
        {typeof value === "object" && value && <span>· 可用 {bytes(value.available)}</span>}
      </div>;
    })}
  </div>;
}

function Usage({ label, value, limit }: { label: string; value: number | Capacity | null; limit?: number }) {
  const space = typeof value === "object" ? value : null;
  const pct = percent(value);
  // Alerts and samples poll separately. The bar represents this sample only.
  return <div data-high={pct != null && limit != null && pct >= limit}>
    <dt>{label}</dt>
    <dd>{pct != null ? pct.toFixed(1) + "%" : "未提供"}</dd>
    {pct != null && <dd className="usage-bar">
      <progress value={pct} max={100} aria-label={label} />
      {space && <small><span>可用 {bytes(space.available)}</span> / <span>共 {bytes(space.total)}</span></small>}
      {limit != null && <small>提醒阈值 {limit}%</small>}
    </dd>}
  </div>;
}

function speed(value: number | null) {
  return value == null ? "未提供" : bytes(value) + "/s";
}

export function HostResources({ limits, sample }: { limits?: Limits; sample?: HostMetrics | null }) {
  return <section aria-label="面板主机" className="host-resources">
    <div className="report-heading">
      <h3><Icon name="monitor" />面板主机</h3>
      {sample && <small>采样于 {new Date(sample.ts).toLocaleTimeString()} · 每 20 秒更新</small>}
    </div>
    {sample ? <>
      <dl className="report-summary usage-summary">
        <Usage label="CPU 使用率" value={sample.cpuPct} limit={limits?.cpu} />
        <Usage label="内存使用率" value={sample.memory} limit={limits?.memory} />
        <Usage label="数据盘使用率" value={sample.disk} limit={limits?.disk} />
        <div><dt><Icon name="down" size={16} />网络接收</dt><dd>{speed(sample.receivedPerSec)}</dd></div>
        <div><dt><Icon name="up" size={16} />网络发送</dt><dd>{speed(sample.sentPerSec)}</dd></div>
      </dl>
      <small>数据盘指面板数据所在卷。网络速率按接收和发送分别统计。</small>
    </> : <p>{sample === null ? "主机数据暂时不可用，稍后自动重试。" : "正在采样…"}</p>}
  </section>;
}
