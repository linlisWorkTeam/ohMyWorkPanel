# 默认工作台

默认入口面向实际账号和项目。设计起点为 [Design 1105](https://ohmyworkpanel-design-1105.icedblkamericano.chatgpt.site/)。原版逐字节移植的样式和“演示数据”顶栏已移除。该参考站仅记录早期设计来源，当前界面以[体验规范](../../docs/reference/workbench-ux.md)和经过评审的本地基准图为准。

- `PreviewWorkbench.tsx` 组装群标题、协作、输入和成员面板。`WorkspaceNavigation.tsx` 负责群导航和平台入口。`useWorkbenchPanels.ts` 管理抽屉、焦点和键盘行为。
- `PreviewPages.tsx` 连接群页面、平台和个人设置。登录、邀请和桌面引导在 `src/accounts/`，平台监控在 `src/observability/`。未开放的扩展继续保留在内部。
- `preview.css` 管理主布局。`navigation.css`、`transcript.css`、`inspector.css`、`pages.css` 分别负责导航、对话、侧栏及页面。新样式使用语义主题变量，纳入 `pnpm run check:colors`。
- 使用 `?legacy=1` 或本地偏好 `omwp.design=legacy` 可检查旧入口。两套入口共享部分业务组件。自动检查和合成场景的边界见[操作说明](../../docs/how-to/verify-workbench-ux.md)。
