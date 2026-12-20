import { useEffect, useState } from "react";
import { Icon } from "../components/ui";
import { api } from "../api";
import { pollMonitor, type RuntimeMetrics } from "./report";

export function RuntimeHealth() {
  const [data, setData] = useState<RuntimeMetrics | null>();
  useEffect(() => pollMonitor(api.getRuntimeMetrics, setData), []);
  return <section aria-label="执行环境" className="host-resources runtime-health">
    <div className="report-heading">
      <h3><Icon name="agents" />执行环境</h3>
      {data && <small>{data.onlineUsers === null ? "本机单用户" : "网页在线 " + data.onlineUsers + " 人"}</small>}
    </div>
    {data ? <>
      <p>{data.runnerSupported
        ? "每 20 秒检查一次可执行文件，登录状态未验证。成员受阻时请检查停用状态和成员配置的路径。"
        : "此服务器无法使用本地 CLI。网页执行 CLI 需要 Linux Runner。"}</p>
      <dl className="report-summary">
        {data.tools.map(tool => <div key={tool.id} data-blocked={tool.blocked > 0}>
          <dt>{tool.name}</dt>
          <dd>{!data.runnerSupported ? "不支持" : tool.installed ? "已检测到文件" : "默认位置未检测到"}</dd>
          <small>{tool.members ? tool.members + " 名成员，" + tool.blocked + " 名受阻" : "暂无项目成员"}</small>
        </div>)}
      </dl>
    </> : <p>{data === null ? "执行环境暂时不可用，稍后自动重试。" : "正在检查执行环境…"}</p>}
  </section>;
}
