### SQLite
- ohMyWorkPanel 的本地持久化层基于 SQLite，所有用户数据（账号、群组、工作区、任务状态等）保存在本机 SQLite 文件中。
- 数据目录可通过 `OHMYWORKPANEL_DATA_DIR` 指定；修改前需备份 SQLite 文件。
- 作为 Rust 后端（`src-tauri`）的直接存储引擎，不涉及外部数据库服务或云托管。