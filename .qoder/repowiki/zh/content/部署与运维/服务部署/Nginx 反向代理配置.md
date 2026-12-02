# Nginx 反向代理配置

<cite>
**本文引用的文件**   
- [proxy.cjs](file://proxy.cjs)
- [linlis-work-panel-proxy.service](file://deploy/systemd/linlis-work-panel-proxy.service)
- [ohmyworkpanel-proxy.service](file://deploy/systemd/ohmyworkpanel-proxy.service)
</cite>

## 目录
1. [引言](#引言)
2. [项目结构](#项目结构)
3. [核心组件](#核心组件)
4. [架构总览](#架构总览)
5. [详细组件分析](#详细组件分析)
6. [依赖关系分析](#依赖关系分析)
7. [性能与优化建议](#性能与优化建议)
8. [故障排查指南](#故障排查指南)
9. [结论](#结论)
10. [附录：Nginx 参考配置清单](#附录nginx-参考配置清单)

## 引言
本文件面向需要在生产环境部署 Linlis Work Panel / ohMyWorkPanel 的运维与开发人员，提供一份完整的 Nginx 反向代理配置文档。内容覆盖 HTTP 到 HTTPS 重定向、SSL 证书、WebSocket 支持、静态资源缓存、请求头转发、负载均衡与多实例部署、连接池与缓冲区、超时控制、Gzip 压缩与 HTTP/2 启用等关键主题，并结合仓库中现有的 Node.js 代理实现与 systemd 服务定义，给出可落地的部署方案。

## 项目结构
仓库中包含一个用于本地或前置代理的 Node.js 脚本，以及多个 systemd 服务单元，用于在 Linux 上托管该代理进程。Nginx 作为外部入口网关，将公网流量安全地转发至后端应用或该 Node.js 代理。

```mermaid
graph TB
Client["客户端浏览器"] --> Nginx["Nginx 反向代理<br/>HTTPS/HTTP/2/Gzip"]
Nginx --> NodeProxy["Node.js 认证代理<br/>:9090 -> :8080"]
NodeProxy --> App["后端应用服务<br/>:8080"]
```

**图示来源**
- [proxy.cjs:5-7](file://proxy.cjs#L5-L7)
- [proxy.cjs:74-76](file://proxy.cjs#L74-L76)
- [linlis-work-panel-proxy.service:1-17](file://deploy/systemd/linlis-work-panel-proxy.service#L1-L17)
- [ohmyworkpanel-proxy.service:1-17](file://deploy/systemd/ohmyworkpanel-proxy.service#L1-L17)

**章节来源**
- [proxy.cjs:1-77](file://proxy.cjs#L1-L77)
- [linlis-work-panel-proxy.service:1-17](file://deploy/systemd/linlis-work-panel-proxy.service#L1-L17)
- [ohmyworkpanel-proxy.service:1-17](file://deploy/systemd/ohmyworkpanel-proxy.service#L1-L17)

## 核心组件
- Node.js 认证代理（proxy.cjs）
  - 监听本机端口 9090，将 HTTP 请求转发到后端 8080。
  - 对 WebSocket 升级进行透传，并将 URL 查询参数中的 token 注入 Authorization 请求头。
  - 错误时返回 502。
- systemd 服务单元
  - linlis-work-panel-proxy.service 与 ohmyworkpanel-proxy.service 分别以 root 用户启动 proxy.cjs，并设置自动重启策略。
  - 依赖各自的主服务（linlis-work-panel.service 或 ohmyworkpanel.service）。

**章节来源**
- [proxy.cjs:8-29](file://proxy.cjs#L8-L29)
- [proxy.cjs:31-72](file://proxy.cjs#L31-L72)
- [linlis-work-panel-proxy.service:1-17](file://deploy/systemd/linlis-work-panel-proxy.service#L1-L17)
- [ohmyworkpanel-proxy.service:1-17](file://deploy/systemd/ohmyworkpanel-proxy.service#L1-L17)

## 架构总览
推荐的生产拓扑如下：
- 客户端通过 HTTPS 访问 Nginx。
- Nginx 负责 TLS 终止、HTTP/2、Gzip、静态资源缓存、限流与安全头。
- Nginx 将 API 与 WebSocket 请求反向代理到 Node.js 代理（:9090），由后者注入认证信息并转发到后端应用（:8080）。
- 静态资源可由 Nginx 直接缓存，减少后端压力。

```mermaid
sequenceDiagram
participant C as "客户端"
participant N as "Nginx"
participant P as "Node.js 代理( : 9090)"
participant A as "后端应用( : 8080)"
C->>N : HTTPS 请求
N->>P : 反向代理(保留 Host/Authorization)
P->>A : 转发请求(必要时注入 Authorization)
A-->>P : 响应
P-->>N : 响应
N-->>C : 响应(可能含 Gzip/缓存头)
Note over N,P : WebSocket 升级路径
C->>N : Upgrade : websocket
N->>P : Upgrade : websocket
P->>A : Upgrade : websocket(携带 Sec-* 头)
A-->>P : 101 Switching Protocols
P-->>N : 101 Switching Protocols
N-->>C : 101 Switching Protocols
```

**图示来源**
- [proxy.cjs:31-72](file://proxy.cjs#L31-L72)
- [proxy.cjs:8-29](file://proxy.cjs#L8-L29)

## 详细组件分析

### Node.js 认证代理（proxy.cjs）
- 功能要点
  - 普通 HTTP 请求：复制请求头并转发；若存在 Authorization，则显式传递。
  - WebSocket 升级：解析 URL 查询参数 token，移除 token 后重写 path，构造上游 WebSocket 握手头，并在成功升级后双向管道传输数据。
  - 错误处理：代理请求失败时返回 502；WebSocket 握手失败时销毁 socket。
- 关键行为
  - 监听地址：127.0.0.1:9090
  - 上游地址：127.0.0.1:8080
  - WebSocket 协议头透传：Upgrade、Connection、Sec-WebSocket-Key/Version/Extensions/Protocol。
  - 认证注入：从 URL 查询参数读取 token，并以 Bearer 形式写入 Authorization。

```mermaid
flowchart TD
Start(["进入代理"]) --> CheckWS{"是否 WebSocket 升级?"}
CheckWS --> |否| HTTPPath["构建选项并转发请求"]
HTTPPath --> ErrorCheck{"上游是否出错?"}
ErrorCheck --> |是| Return502["返回 502"]
ErrorCheck --> |否| PipeRes["管道响应给客户端"]
CheckWS --> |是| WSBuild["构造握手头并发起升级"]
WSBuild --> WSError{"握手失败?"}
WSError --> |是| DestroySock["销毁 socket"]
WSError --> |否| PipeWS["双向管道传输数据"]
PipeRes --> End(["结束"])
Return502 --> End
DestroySock --> End
PipeWS --> End
```

**图示来源**
- [proxy.cjs:8-29](file://proxy.cjs#L8-L29)
- [proxy.cjs:31-72](file://proxy.cjs#L31-L72)

**章节来源**
- [proxy.cjs:8-29](file://proxy.cjs#L8-L29)
- [proxy.cjs:31-72](file://proxy.cjs#L31-L72)

### systemd 服务单元
- linlis-work-panel-proxy.service
  - 描述：LinlisWorkPanel 认证代理（端口 9090 -> 8080）
  - 依赖：After network.target 与 linlis-work-panel.service；Wants linlis-work-panel.service
  - 运行：Type=simple，User=root，WorkingDirectory=/AI/LinlisWorkPanel，ExecStart=/usr/bin/node proxy.cjs
  - 重启：Restart=always，RestartSec=3
- ohmyworkpanel-proxy.service
  - 描述：ohMyWorkPanel 认证代理（端口 9090 -> 8080）
  - 依赖：After network.target 与 ohmyworkpanel.service；Wants ohmyworkpanel.service
  - 运行：Type=simple，User=root，WorkingDirectory=/AI/ohMyWorkPanel，ExecStart=/usr/bin/node proxy.cjs
  - 重启：Restart=always，RestartSec=3

**章节来源**
- [linlis-work-panel-proxy.service:1-17](file://deploy/systemd/linlis-work-panel-proxy.service#L1-L17)
- [ohmyworkpanel-proxy.service:1-17](file://deploy/systemd/ohmyworkpanel-proxy.service#L1-L17)

## 依赖关系分析
- Nginx 不直接依赖仓库代码，但需按以下契约对接：
  - 上游代理：http://127.0.0.1:9090
  - WebSocket 路径：保持 Upgrade/Connection/Sec-* 头透传
  - 认证方式：URL 查询参数 token（由 Nginx 或前端拼接），或由前端在请求头中携带 Authorization（Node.js 代理会透传）
- Node.js 代理依赖：
  - 后端应用：http://127.0.0.1:8080
  - 系统服务：systemd 管理其生命周期

```mermaid
graph LR
Nginx["Nginx"] --> Proxy["Node.js 代理(:9090)"]
Proxy --> App["后端应用(:8080)"]
```

**图示来源**
- [proxy.cjs:5-7](file://proxy.cjs#L5-L7)
- [proxy.cjs:74-76](file://proxy.cjs#L74-L76)

**章节来源**
- [proxy.cjs:5-7](file://proxy.cjs#L5-L7)
- [proxy.cjs:74-76](file://proxy.cjs#L74-L76)

## 性能与优化建议
以下为在生产环境中建议启用的 Nginx 优化项（概念性说明，非仓库内具体配置）：
- 连接与缓冲
  - 合理设置 worker_processes、worker_connections
  - 调整 proxy_buffer_size、proxy_buffers、proxy_busy_buffers_size
  - 开启 keepalive 连接，减少握手开销
- 超时控制
  - proxy_connect_timeout、proxy_send_timeout、proxy_read_timeout
  - send_timeout、client_body_timeout、client_header_timeout
- 压缩与协议
  - 启用 gzip 与 gzip_types
  - 启用 HTTP/2（listen 443 ssl http2）
- 静态资源
  - 为静态文件设置 expires 与 Cache-Control
  - 使用 etag/if-modified-since 提升缓存命中率
- 负载均衡与多实例
  - upstream 定义多个后端节点，结合 least_conn 或 ip_hash
  - 健康检查与健康阈值配置
- 安全与头部
  - 添加 HSTS、X-Frame-Options、X-Content-Type-Options 等安全头
  - 限制请求体大小与速率限制

[本节为通用指导，不涉及具体源码文件]

## 故障排查指南
- WebSocket 无法建立
  - 确认 Nginx 已正确透传 Upgrade、Connection、Sec-WebSocket-* 头
  - 确认 Node.js 代理监听的 9090 端口可达，且后端 8080 正常
  - 检查 URL 查询参数 token 是否正确传入并被代理注入 Authorization
- 502 错误
  - 检查 Node.js 代理进程是否存活（systemd status）
  - 检查后端应用是否监听 8080 且可被本机访问
- 认证失败
  - 确认 Authorization 头是否被正确透传或注入
  - 检查后端对 Bearer token 的校验逻辑
- 性能问题
  - 观察 Nginx 日志与状态，定位瓶颈（连接数、缓冲区、超时）
  - 评估是否需要增加后端实例并使用负载均衡

**章节来源**
- [proxy.cjs:23-28](file://proxy.cjs#L23-L28)
- [proxy.cjs:31-72](file://proxy.cjs#L31-L72)
- [linlis-work-panel-proxy.service:7-13](file://deploy/systemd/linlis-work-panel-proxy.service#L7-L13)
- [ohmyworkpanel-proxy.service:7-13](file://deploy/systemd/ohmyworkpanel-proxy.service#L7-L13)

## 结论
仓库提供了轻量级的 Node.js 认证代理与 systemd 服务定义，便于快速集成到现有部署流程。配合 Nginx 作为统一入口，可实现安全的 HTTPS 接入、WebSocket 支持、静态资源缓存与性能优化。建议在 Nginx 层集中处理 TLS、HTTP/2、Gzip 与缓存策略，将认证与协议转换下沉到 Node.js 代理，从而获得清晰的分层与更高的可维护性。

[本节为总结性内容，不涉及具体源码文件]

## 附录：Nginx 参考配置清单
以下为可直接参考的配置要点清单（示例性质，请根据实际域名、证书路径与业务路径调整）：
- 监听与协议
  - listen 80; 用于 HTTP 到 HTTPS 重定向
  - listen 443 ssl http2; 启用 HTTPS 与 HTTP/2
- SSL 证书
  - ssl_certificate、ssl_certificate_key
  - ssl_protocols、ssl_ciphers、ssl_prefer_server_ciphers
- 静态资源缓存
  - location ~* \.(css|js|png|jpg|jpeg|gif|ico|svg|woff|woff2)$ {
      expires 30d;
      add_header Cache-Control "public, immutable";
    }
- 反向代理与 WebSocket
  - location /api/ {
      proxy_pass http://127.0.0.1:9090;
      proxy_set_header Host $host;
      proxy_set_header X-Real-IP $remote_addr;
      proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
      proxy_set_header X-Forwarded-Proto $scheme;
      proxy_http_version 1.1;
      proxy_set_header Upgrade $http_upgrade;
      proxy_set_header Connection "upgrade";
      proxy_set_header Sec-WebSocket-Key $http_sec_websocket_key;
      proxy_set_header Sec-WebSocket-Version $http_sec_websocket_version;
      proxy_set_header Sec-WebSocket-Extensions $http_sec_websocket_extensions;
      proxy_set_header Sec-WebSocket-Protocol $http_sec_websocket_protocol;
    }
- 请求头转发
  - 确保 Authorization、Cookie、Origin、Referer 等必要头被透传
- 性能参数
  - worker_processes auto;
  - worker_connections 1024;
  - client_max_body_size 10m;
  - proxy_buffer_size 16k;
  - proxy_buffers 8 32k;
  - proxy_busy_buffers_size 64k;
  - proxy_connect_timeout 10s;
  - proxy_send_timeout 60s;
  - proxy_read_timeout 60s;
  - send_timeout 60s;
  - keepalive_timeout 65;
- Gzip 压缩
  - gzip on;
  - gzip_types text/plain application/json text/css application/javascript;
  - gzip_min_length 1000;
- 负载均衡与多实例
  - upstream backend {
      server 127.0.0.1:8080;
      server 127.0.0.1:8081;
      # 可选：least_conn; ip_hash;
    }
  - location / {
      proxy_pass http://backend;
      ...
    }

[本节为通用参考，不涉及具体源码文件]