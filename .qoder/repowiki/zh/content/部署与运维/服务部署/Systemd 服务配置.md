# Systemd 服务配置

<cite>
**本文引用的文件**   
- [linlis-work-panel.service](file://deploy/systemd/linlis-work-panel.service)
- [ohmyworkpanel.service](file://deploy/systemd/ohmyworkpanel.service)
</cite>

## 目录
1. [简介](#简介)
2. [项目结构](#项目结构)
3. [核心组件](#核心组件)
4. [架构总览](#架构总览)
5. [详细组件分析](#详细组件分析)
6. [依赖关系分析](#依赖关系分析)
7. [性能与可靠性考虑](#性能与可靠性考虑)
8. [故障排查指南](#故障排查指南)
9. [结论](#结论)
10. [附录：自定义服务模板与最佳实践](#附录自定义服务模板与最佳实践)

## 简介
本文面向运维与开发者，系统化说明 LinlisWorkPanel 与 ohMyWorkPanel 的 systemd 服务配置。重点覆盖以下目标：
- 解析 linlis-work-panel.service 与 ohmyworkpanel.service 的配置结构（Unit、Service、Install）。
- 解释关键参数 User、WorkingDirectory、ExecStart、Environment 的作用与影响。
- 说明服务启动顺序依赖 After=network.target 的含义。
- 提供常用 systemctl 管理命令示例。
- 给出可复用的自定义服务模板与生产最佳实践。

## 项目结构
两个服务的 unit 文件位于 deploy/systemd 目录中，分别对应两条独立的生产 Web 服务：
- linlis-work-panel.service：LinlisWorkPanel 生产服务单元。
- ohmyworkpanel.service：ohMyWorkPanel 生产服务单元。

```mermaid
graph TB
A["deploy/systemd"] --> B["linlis-work-panel.service"]
A --> C["ohmyworkpanel.service"]
B --> D["系统运行时<br/>User / WorkingDirectory / ExecStart / Environment"]
C --> E["系统运行时<br/>User / WorkingDirectory / ExecStart / Environment"]
```

图示来源
- [linlis-work-panel.service:1-20](file://deploy/systemd/linlis-work-panel.service#L1-L20)
- [ohmyworkpanel.service:1-20](file://deploy/systemd/ohmyworkpanel.service#L1-L20)

章节来源
- [linlis-work-panel.service:1-20](file://deploy/systemd/linlis-work-panel.service#L1-L20)
- [ohmyworkpanel.service:1-20](file://deploy/systemd/ohmyworkpanel.service#L1-L20)

## 核心组件
每个 .service 文件由三个标准段组成：
- Unit：描述服务元数据与启动依赖。
- Service：定义进程模型、运行用户、工作目录、启动命令与环境变量、重启策略等。
- Install：声明服务在哪个目标下被启用（WantedBy）。

两个服务的关键差异在于：
- 二进制路径与安装目录不同（/opt/linlis-workpanel/prod vs /opt/ohmyworkpanel/prod）。
- 环境变量前缀不同（LINLIS_* vs OHMYWORKPANEL_*），用于隔离两套实例的数据与静态资源路径。
- 端口默认均为 8080，但可通过各自的环境变量覆盖。

章节来源
- [linlis-work-panel.service:1-20](file://deploy/systemd/linlis-work-panel.service#L1-L20)
- [ohmyworkpanel.service:1-20](file://deploy/systemd/ohmyworkpanel.service#L1-L20)

## 架构总览
下图展示 systemd 如何拉起两个独立的 Web 服务进程，并强调网络就绪后再启动。

```mermaid
sequenceDiagram
participant OS as "Linux 内核"
participant SD as "systemd"
participant NET as "网络子系统"
participant LWP as "linlis-work-panel.service"
participant OWP as "ohmyworkpanel.service"
OS->>SD : 启动系统
SD->>NET : 等待网络就绪
NET-->>SD : network.target 已满足
SD->>LWP : 启动 LinlisWorkPanel 进程
SD->>OWP : 启动 ohMyWorkPanel 进程
LWP-->>SD : 监听端口默认 8080
OWP-->>SD : 监听端口默认 8080
```

图示来源
- [linlis-work-panel.service:2-3](file://deploy/systemd/linlis-work-panel.service#L2-L3)
- [ohmyworkpanel.service:2-3](file://deploy/systemd/ohmyworkpanel.service#L2-L3)

## 详细组件分析

### linlis-work-panel.service 配置解析
- Unit
  - Description：服务描述，标识为 LinlisWorkPanel Web 服务器（生产冻结槽位）。
  - After=network.target：确保在网络可用后再启动该服务。
- Service
  - Type=simple：主进程即为服务进程，退出即视为停止。
  - User=root：以 root 身份运行（生产环境建议最小权限原则，见“最佳实践”）。
  - WorkingDirectory=/opt/linlis-workpanel/prod：进程工作目录。
  - ExecStart=/opt/linlis-workpanel/prod/bin/linlis-work-panel-server：实际启动的二进制路径。
  - Environment：一组键值对，用于注入运行时配置，包括数据目录、Web 静态资源目录、端口、根目录以及 Codex 代理脚本路径。
  - Restart=always：异常退出时自动重启。
  - RestartSec=5：重启间隔秒数。
- Install
  - WantedBy=multi-user.target：在多用户模式（典型生产运行级别）下启用。

章节来源
- [linlis-work-panel.service:1-20](file://deploy/systemd/linlis-work-panel.service#L1-L20)

### ohmyworkpanel.service 配置解析
- Unit
  - Description：服务描述，标识为 ohMyWorkPanel Web 服务器（生产冻结槽位）。
  - After=network.target：同上。
- Service
  - Type=simple：同上。
  - User=root：同上。
  - WorkingDirectory=/opt/ohmyworkpanel/prod：进程工作目录。
  - ExecStart=/opt/ohmyworkpanel/prod/bin/ohmyworkpanel-server：实际启动的二进制路径。
  - Environment：与 linlis-work-panel 类似，但使用 OHMYWORKPANEL_* 前缀，实现配置隔离。
  - Restart=always 与 RestartSec=5：同上。
- Install
  - WantedBy=multi-user.target：同上。

章节来源
- [ohmyworkpanel.service:1-20](file://deploy/systemd/ohmyworkpanel.service#L1-L20)

### 关键参数语义对照表
- User：指定服务进程的运行用户。root 拥有最高权限，便于访问系统级资源，但安全风险较高；生产建议使用专用低权限账户并配合文件系统权限控制。
- WorkingDirectory：服务进程启动时的当前目录，影响相对路径解析与日志输出位置。
- ExecStart：必须为绝对路径的可执行文件，systemd 不会搜索 PATH。
- Environment：向子进程注入环境变量，常用于切换数据目录、静态资源目录、端口、根路径与外部脚本路径。
- Type=simple：最常见类型，表示主进程即服务进程。
- Restart=always：无论退出码为何都重启，适合守护型服务。
- RestartSec=5：避免频繁重启导致抖动。
- After=network.target：保证网络栈就绪后再启动服务，避免端口绑定失败或依赖网络的初始化失败。
- WantedBy=multi-user.target：在常规多用户目标下启用服务。

章节来源
- [linlis-work-panel.service:5-16](file://deploy/systemd/linlis-work-panel.service#L5-L16)
- [ohmyworkpanel.service:5-16](file://deploy/systemd/ohmyworkpanel.service#L5-L16)

## 依赖关系分析
- 启动顺序依赖
  - 两个服务均声明 After=network.target，确保网络接口与基础网络服务可用后再启动。
  - 未声明 Wants/Requires，因此不强制要求特定服务存在，仅保证顺序。
- 端口冲突风险
  - 两个服务默认端口均为 8080。若在同一主机同时启用，需通过环境变量调整其中一个服务的端口，避免端口冲突。
- 进程模型
  - Type=simple 意味着 systemd 直接跟踪主进程 PID；若进程崩溃，Restart=always 会触发重启。

```mermaid
flowchart TD
Start(["systemd 启动"]) --> WaitNet["等待 network.target 就绪"]
WaitNet --> LaunchLWP["启动 linlis-work-panel.service"]
WaitNet --> LaunchOWP["启动 ohmyworkpanel.service"]
LaunchLWP --> BindPort{"端口是否可用?"}
LaunchOWP --> BindPort
BindPort --> |是| Running["服务进入运行状态"]
BindPort --> |否| Error["端口冲突或权限不足"]
Running --> Monitor["systemd 监控进程存活"]
Monitor --> Crash{"进程是否崩溃?"}
Crash --> |是| Restart["按 RestartSec 重试"]
Crash --> |否| Running
```

图示来源
- [linlis-work-panel.service:2-3](file://deploy/systemd/linlis-work-panel.service#L2-L3)
- [ohmyworkpanel.service:2-3](file://deploy/systemd/ohmyworkpanel.service#L2-L3)
- [linlis-work-panel.service:5-16](file://deploy/systemd/linlis-work-panel.service#L5-L16)
- [ohmyworkpanel.service:5-16](file://deploy/systemd/ohmyworkpanel.service#L5-L16)

章节来源
- [linlis-work-panel.service:1-20](file://deploy/systemd/linlis-work-panel.service#L1-L20)
- [ohmyworkpanel.service:1-20](file://deploy/systemd/ohmyworkpanel.service#L1-L20)

## 性能与可靠性考虑
- 进程模型
  - simple 类型简单直观，适合单进程 Web 服务；如需更精细的生命周期管理，可考虑 notify 或 forking 类型（需应用支持）。
- 重启策略
  - always + RestartSec=5 提供快速自愈能力；在高并发场景下建议结合健康检查与限流保护。
- 资源隔离
  - 建议为每个服务分配独立用户与目录，避免共享状态污染；必要时使用 cgroups 限制 CPU/内存。
- 日志与可观测性
  - 将日志输出到 journald 或独立日志目录，便于集中采集与分析。
- 安全加固
  - 避免长期以 root 运行；使用 Capability 或 SELinux/AppArmor 进行最小权限控制。

[本节为通用指导，无需具体文件引用]

## 故障排查指南
- 查看服务状态
  - systemctl status linlis-work-panel.service
  - systemctl status ohmyworkpanel.service
- 启动/停止/重启
  - systemctl start linlis-work-panel.service
  - systemctl stop ohmyworkpanel.service
  - systemctl restart linlis-work-panel.service
- 查看实时日志
  - journalctl -u linlis-work-panel.service -f
  - journalctl -u ohmyworkpanel.service -f
- 常见问题定位
  - 端口占用：确认 8080 未被其他进程占用；如冲突，修改对应服务的端口环境变量。
  - 权限不足：确认 ExecStart 指向的二进制与 WorkingDirectory 对 User 可读可执行。
  - 环境变量缺失：检查 Environment 是否完整，尤其是数据目录与静态资源目录路径。
  - 网络未就绪：确认 After=network.target 生效，必要时检查网络服务是否延迟启动。

章节来源
- [linlis-work-panel.service:5-16](file://deploy/systemd/linlis-work-panel.service#L5-L16)
- [ohmyworkpanel.service:5-16](file://deploy/systemd/ohmyworkpanel.service#L5-L16)

## 结论
linlis-work-panel.service 与 ohmyworkpanel.service 是两个结构一致、相互独立的生产服务单元。它们通过 After=network.target 保证网络就绪后启动，使用 Type=simple 与 Restart=always 提供基础自愈能力，并通过 Environment 实现配置隔离。生产部署时建议遵循最小权限原则、端口规划与日志规范，以确保稳定性与可维护性。

[本节为总结性内容，无需具体文件引用]

## 附录：自定义服务模板与最佳实践

### 自定义服务模板（可直接复用）
以下为可复用的 systemd 服务模板，适用于任意 Node/Rust/Go 等语言编写的 Web 服务。请根据实际路径与用户名替换占位符。

- 基本结构
  - Unit
    - Description：服务描述
    - After=network.target：网络就绪后启动
  - Service
    - Type=simple：简单进程模型
    - User=<SERVICE_USER>：推荐创建专用低权限用户
    - WorkingDirectory=<APP_DIR>：应用安装目录
    - ExecStart=<APP_BIN>：绝对路径的可执行文件
    - Environment：注入必要环境变量（如端口、数据目录、静态资源目录、根路径等）
    - Restart=always：异常退出自动重启
    - RestartSec=5：重启间隔
  - Install
    - WantedBy=multi-user.target：在多用户模式下启用

- 关键要点
  - 始终使用绝对路径（ExecStart、WorkingDirectory）。
  - 使用专用用户运行服务，避免 root。
  - 通过 Environment 隔离不同实例的配置。
  - 明确端口规划，避免同一主机上的端口冲突。
  - 将数据目录与静态资源目录分离，便于备份与迁移。
  - 在生产环境中开启日志轮转与监控告警。

[本节为概念性模板，无需具体文件引用]

### 常见命令速查
- 启用/禁用开机自启
  - systemctl enable linlis-work-panel.service
  - systemctl disable ohmyworkpanel.service
- 重载配置（修改 unit 文件后）
  - systemctl daemon-reload
- 查看依赖关系
  - systemctl list-dependencies linlis-work-panel.service
- 查看环境变量
  - systemctl show linlis-work-panel.service | grep Environment

[本节为通用指导，无需具体文件引用]