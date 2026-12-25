# 项目主页与工作台体验

[官网](https://linlisworkteam.github.io/ohMyWorkPanel/)首屏嵌入[工作台](https://linlisworkteam.github.io/ohMyWorkPanel/prototype/)。点击[体验真实交互原型](https://linlisworkteam.github.io/ohMyWorkPanel/#prototype)展开同一个窗口，收起保留进度。单独打开会创建新会话。

1. 在「活动报名」中编辑示例消息。点击角色切换提及，或直接输入名字。无提及只发群消息。清空输入后可「恢复示例」。核对派工顺序，独立的 @ 提及无法识别时需先修正，演示保留草稿并阻止整条发送。
2. 发送派工，按「完成本步」逐个推进。每个角色展示对应项目的预设建议。改变文字会更新工作单原文，模型不会分析输入。
3. 在「验收交付」逐项检查。如需修改，填写原因退回并重派。如要通过验收，请先清空退回原因。执行完成、通过验收、确认交付是三个独立动作。执行过程中未发出的消息单独保留，重派后恢复，新建下一版时可继续编辑。
4. 交付后可下载纯文本工作单或创建下一版。在「版本回放」选择历史版本，拖动或播放事件至交付即可重新下载该版工作单。切换群组可体验另一组示例。

## 边界与实现

- 复用 [v2.2.0](https://github.com/linlisWorkTeam/ohMyWorkPanel/releases/tag/v2.2.0) 的 [Design 1105](../src/design/README.md) 样式、[页面与按钮组件](../src/components/ui/)、[提及解析](../src/chat/mentions.ts)和[发送键规则](../src/chat/sendKey.ts)。交互参考[首启协作引导](../src/accounts/GuideNextStep.tsx)。构建剔除外部字体引用。
- 原型独立装配工作台。只使用示例角色和内存事件，不加载完整应用、登录、Tauri、订阅、模型或真实工具。原型的 CSP 禁止网络连接。刷新或重置会清除记录。不要输入敏感数据，主动下载的文件会保留在本机。
- 工作单是演示材料。核对和交付仅改变本页记录，不构成实际代码测试、验收或发布。

## 从仓库根目录构建和验证

使用仓库指定 Node.js 与 pnpm 版本。构建复用现有依赖，无需运行产品后端。

```bash
pnpm install --frozen-lockfile
node site/build.mjs
pnpm exec vitest run site/prototype/session.test.ts
pnpm exec tsc --noEmit --skipLibCheck --strict --moduleResolution bundler --module ESNext --target ES2022 --jsx react-jsx site/prototype/*.ts*
python3 -m http.server 8120 --bind 127.0.0.1 --directory output/pages
```

另开终端执行以下命令。没有 Playwright 浏览器缓存时将路径替换为本机 Chromium。

```bash
CHROMIUM_PATH=/usr/bin/chromium node site/check.mjs
```

官网继续使用 `gh-pages` 分支根目录。合入后从已核验的 main 构建，在独立的 gh-pages 工作树同步 `output/pages/index.html`、`prototype/` 和 `.nojekyll`，只提交站点输出，保留其他文件和设置。核对 Pages 部署成功后，可将官网完整 URL（含末尾斜线）作为 `site/check.mjs` 的参数复验。不要向主线提交生成物。
