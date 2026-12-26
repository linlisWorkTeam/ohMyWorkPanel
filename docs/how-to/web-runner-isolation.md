# Web 管理员引导与本地 CLI Runner

## 管理员首次登录或从旧版升级

Web 服务保留已有的自定义管理员密码。旧版默认密码已停用。仅全新 Web 数据库在未配置管理员凭据时支持首次设置。通过可信连接打开页面，从服务端独立数据目录读取本次启动的 `web-setup-code`，输入设置码并为 `root` 设置至少 16 字节的强密码。设置完成前重启需重新读取。设置成功后会自动登录，设置码文件随即移除。旧库升级不开放此入口。

管理员可以在 Web 服务的 systemd drop-in 中设置 `OHMYWORKPANEL_ADMIN_PASSWORD_FILE`，指向仅服务用户可读的文件。文件内容为至少 16 字节的独立强密码，末尾换行会被移除。启动后验证管理员登录，再从服务配置移除该变量并移走引导文件。密码文件仅用于引导，不能重置已有的自定义密码。若变量仍指向已移走的文件，或只将变量设为空字符串，服务会报“无法读取管理员密码文件”。若仍需使用该文件，先修正路径和权限。已确认登录时，移除启动配置中的变量，确认服务管理器已加载更新后的配置，再用原数据目录启动。若使用终端启动，请在同一终端执行 `unset OHMYWORKPANEL_ADMIN_PASSWORD_FILE`。

从缺少管理员标志列的旧库升级时，迁移只给原始内置管理员恢复该标志，再执行密码引导。已有管理员标志的数据库保留现有角色。

首次升级会使旧 Web 会话失效一次。服务为该数据目录生成并保存独立的 Web 签名密钥，后续重启复用。灰度应使用独立数据目录和独立凭据，克隆数据库时应在灰度副本移除 `web_jwt_signing_key` 设置。发布 drain 和群公告脚本分别通过 `OHMYWORKPANEL_DRAIN_PASS` 和 `CANARY_PASS` 提供该环境的管理员密码。

## 给一个项目群授权本地 CLI

1. 在 Linux 主机安装支持 `--bind-fd` 和 `--disable-userns` 的 Bubblewrap（0.12 及以上），以及 util-linux 的 `setpriv` 和系统 Python 3，允许该 Runner 账户创建非特权 user namespace。对于受限宿主，应在灰度先确认 Bubblewrap 可以启动。
2. 为 root 服务创建专用非 root UID/GID。若服务已经以非 root 运行，配置使用该服务的有效 UID/GID。授予该身份访问对应工作区所需的目录权限和默认 ACL，保持服务配置、工具目录和授权目录的上级路径由运维控制。
3. 在独立的项目目录放置 Runner 可读写的文件。每个群只授权一个根目录，群配置中的工作区须与授权匹配，群间授权不可重叠。成员可在群根下选择已存在的子目录，默认使用项目根。项目目录应排除服务源码、部署脚本、数据库、宿主凭据和其他信任域的嵌套挂载。
4. 将 CLI 安装在系统工具目录，或受运维控制的 `/opt/ohmyworkpanel-runner-tools`，后者的 `bin` 加入 Runner PATH。用 systemd drop-in 的 `OHMYWORKPANEL_RUNNER_CONFIG` 指向管理员维护的 JSON 文件。下面的 UID、GID 和群 ID 是示例值。

~~~json
{
  "uid": 1201,
  "gid": 1201,
  "network": false,
  "workspaces": {
    "project-group-id": "/srv/runner-projects/example"
  }
}
~~~

Runner 将选定的目录挂载为 `/workspace`，将工具和必要系统文件只读挂载。Runner 使用临时 HOME，Web CLI 不导入宿主登录目录或恢复上一次 CLI 会话。Codex 代理模式使用成员 API Key，不读取宿主凭据。需要外部模型或本机模型代理时，由运维评估后设置 `network: true`。打开此项会共享主机网络命名空间，应由主机网络策略限制该身份可访问的服务。

没有合法授权、工具、可用身份或可用沙箱时，本地 CLI 任务直接报告失败。Web 上的 CLI 安装改由主机管理员完成，模型目录使用静态目录。需要使用工作区交接和记忆文件的任务，可以由 CLI 在授权目录内读取。桌面继续使用当前登录用户配置，Mock、HTTP chatbot 和 Connecter 走各自的执行路径。

Web 先把群公告和经验保存到数据库，再用 Runner 身份同步授权工作区文件。同步拒绝符号链接和多链接文件。文件同步失败时数据库记录仍可用，服务日志会记录原因。

## 验证

使用全新的临时数据目录和合成工作区。单元测试验证自定义密码在重启时保留、旧版默认密码停用，以及群授权和数据目录限制。Linux 命名空间验证需要普通用户、Bubblewrap 和 util-linux。

~~~bash
cargo test --locked --manifest-path src-tauri/Cargo.toml --no-default-features --lib
RUNNER_SMOKE_PARENT_ONLY=present cargo test --locked --manifest-path src-tauri/Cargo.toml --no-default-features --lib runner_mounts_only_selected_workspace_and_runs_non_root -- --ignored
~~~
