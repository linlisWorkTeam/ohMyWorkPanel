# 导出并回放 WorkPanel 群聊

## 导出一整个群

在运行 WorkPanel 的主机执行。使用你有权读取的 WorkPanel SQLite（Web 是服务数据目录里的库；桌面版是应用数据目录里的库），不要把数据库传给播放器。需要 Python 3.10+。

```bash
python scripts/replay/export.py --db /path/to/ohmyworkpanel.sqlite3 --list
python scripts/replay/export.py --db /path/to/ohmyworkpanel.sqlite3 \
  --group '<上一步显示的群 ID>' --theme cyberpunk --out group.wpreplay.json
```

`--viewer '<成员 ID>'` 可选，默认以群主视角显示自己的气泡。工作台默认深色，可加 `--light`；经典布局请用 `--layout classic --theme atlas`（主题可改为自己的当前主题）。导出使用只读事务，不需停服务。直接读取运行中的库，或使用完整 SQLite 备份；不要只复制正在写入的主文件而遗漏 WAL。输出文件不会覆盖现有文件。

## 在面板和独立页面打开同一文件

- 面板：选中任一群 → **扩展** → **群聊回放** → **导入回放**。面板不会将文件导入当前群。
- 独立运行：

  ```bash
  pnpm install --frozen-lockfile
  pnpm run build:replay
  python -m http.server 8793 --bind 127.0.0.1 --directory dist/replay
  ```

  打开 `http://127.0.0.1:8793/` 导入同一个文件。输出是静态目录，也可放入其他站点；无需 Panel、后端、登录或模型。编译后的目录可在断网机器运行。内置示例使用 `?demo=rsi`；不带参数时只提供本机文件导入。
- “协作”重放气泡与流式片段；“运行”可查看各次运行和它的事件。在长时间空档会快进，进度条和事件详情仍显示原时间。最后一格是导出时的持久化快照。

## 哪些信息会出现

包含历史消息、已保留的历史成员、运行关系、阶段和流式记录、失败/取消、评审事件、附件名称及大小。不打包附件二进制，也不恢复未落库的事件或被删除的数据。附件、模型请求/思考通道和工具产物只在源日志确有记录时展示。历史主题以导出时所选主题为准。

网页端的人工评审可能只记在审计日志里。导出器只转录与当前群的运行精确匹配的评审记录，并去重；审计日志被清理时，只能显示最终评审状态，无法还原决策时间。

日志可能含私密原文、工具输出、项目路径或凭据。导出文件不自动脱敏。公开分享前只发布逐项核对并授权的副本；不要把原始数据库或回放导出提交到 Git。仓内的 RSI 示例依据 [公开的团队运行复盘](https://github.com/linlisWorkTeam/ohMyWorkPanel/blob/cc64cdb5925c3ca2380b91110da3307b6a790912/benchmarks/cannbench/rebuild-v2/evidence/team-operation-reflection.md) 重建，台词与时间为示意。
