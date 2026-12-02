## 1. 采用的系统/方法

- **纯 CSS + CSS Custom Properties**：项目没有引入 Tailwind、Ant Design、MUI 等 UI 框架，也没有 SCSS/Less 预处理；样式全部是原生 `.css` 文件，通过 `data-theme` 属性选择器切换主题。
- **React + Vite**：构建工具链为 Vite (`vite.config.ts` / `vite.config.web.ts`)，React 19 作为唯一运行时依赖。
- **双套样式层**：
  - `src/shell/tokens.css`：定义全局设计令牌（`--bg/--surf/--elev/--ink/--acc/--line/--ok/--warning/--critical` 等）、字体、布局栅格（`.wp-shell` 四栏布局）、以及各主题的原始色值。
  - `src/themes.css`：在 tokens 之上做“语义别名层”（`--bg-app/--bg-sidebar/--text-on-sidebar/--accent-strong/--brand-mark-bg` 等），并实现主题专属的视觉增强（Cyberpunk 扫描线、Industrial 铆钉条、Noir 高对比等）。
  - `src/styles.css`：业务组件级样式，使用更高层的 `--lp-*` 语义变量（如 `--lp-accent/--lp-text-primary/--lp-bg-elev/--lp-border-l1`），这些变量由 themes.css 注入。
- **无第三方颜色库**：所有颜色以十六进制或 HSL/RGB 字面量直接写在 CSS 中，由脚本强制约束来源。

## 2. 关键文件

| 文件 | 作用 |
|---|---|
| `src/shell/tokens.css` | 基础设计令牌、字体、布局、7 个主题的原始色值定义 |
| `src/themes.css` | 主题语义别名层、全局 chrome（app-shell、sidebar、chat、modal、auth）、主题专属交互效果 |
| `src/styles.css` | 业务组件样式，消费 `--lp-*` 语义变量 |
| `src/theme.tsx` | React `ThemeProvider`、`THEMES` 元数据（id/name/blurb/vibe/swatch）、主题切换 UI |
| `scripts/check-color-purity.mjs` | 颜色纯度检查脚本，禁止非主题源文件出现硬编码颜色字面量 |
| `public/themes/cyberpunk.svg` / `industrial.svg` | 主题预览图资源 |
| `index.html` | 挂载 `<meta name="theme-color">`，由 ThemeProvider 动态同步 |

## 3. 架构与约定

### 3.1 三层 CSS 变量命名空间

1. **底层 token（tokens.css）**：`--bg/--surf/--elev/--ink/--dim/--acc/--acc2/--line/--user/--on-accent/--ok/--warning/--critical/--shadow-color` 等，按主题 `[data-theme=...]` 块分别赋值。每个主题还声明 `--scan/--grain/--breath/--radius-mode` 等视觉开关。
2. **语义别名层（themes.css）**：将底层 token 映射到业务语义，如 `--bg-app/--bg-sidebar/--bg-chat/--bg-surface/--bg-composer/--bg-member/--bg-bubble/--bg-bubble-own/--bg-modal/--bg-auth-card/--text/--text-soft/--text-faint/--text-on-sidebar/--border/--border-soft/--accent-strong/--accent-contrast/--danger/--selected/--hover-sidebar/--ring`，并新增 `--success/--warn/--error` 状态色。
3. **LP 语义层（styles.css）**：进一步抽象出 `--lp-accent/--lp-text-primary/--lp-text-secondary/--lp-text-tertiary/--lp-text-invert/--lp-bg-app/--lp-bg-elev/--lp-bg-panel/--lp-bg-surface/--lp-border-l1/--lp-ring/--lp-shadow-color/--lp-success/--lp-warn/--lp-error` 等，供业务组件直接使用。

### 3.2 主题模型

`src/theme.tsx` 中的 `ThemeId = "atlas" | "cyberpunk" | "industrial" | "forge" | "moss" | "noir" | "minimal"` 与 `THEMES` 数组是单一事实源，每个主题包含 `swatch: [背景, 强调, 强调2]` 三元组。

运行时通过 `ThemeProvider` 把 `document.documentElement.setAttribute("data-theme", theme)`，同时更新 `<meta name="theme-color">` 的 content 为 `--bg-app`，使移动端浏览器地址栏与页面底色一致。

默认主题为 `cyberpunk`（`readStoredTheme` 回退值），主题 ID 持久化在 `localStorage["ohmyworkpanel_theme"]`。

### 3.3 布局策略

- 桌面端采用四栏 Grid：`.wp-shell { grid-template-columns: var(--rail) var(--left) minmax(0,1fr) var(--right); }`，其中 rail=56px、left=232px、right=320px，均可通过 CSS 变量覆盖。
- 响应式断点集中在 `@media (max-width: 1279px)` 和 `@media (max-width: 720px)`：侧栏与右栏变为固定定位的抽屉（`transform: translateX(-100%)`），主列保持第三轨位置不变。
- 触控目标尺寸：按钮/标签/卡片在 `pointer: coarse` 下统一 `min-height: 44px`；群行 `min-height: 56px`；成员行 `min-height: 64px`。

### 3.4 动画与可访问性

- 自定义 keyframes：`typing-bounce`、`avatar-pulse`、`caret-blink`、`wf-pulse`、`wp-vwave`、`wp-blink`、`neon-pulse`、`scan-drift`、`auth-rise`。
- 尊重 `prefers-reduced-motion: reduce`：关闭 roadmap 脉冲、goal/group-nav transition、scanline 叠加等。
- 焦点可见性：多处使用 `outline: 2px solid var(--lp-ring); outline-offset: ...` 保证键盘导航可见。

## 4. 约定与约束

- **颜色字面量禁令**：`scripts/check-color-purity.mjs` 递归扫描 `src/**/*.css|tsx|ts`，匹配 `#[0-9a-f]{3,8}`、`rgb()/rgba()/hsl()/hsla()`、`white`/`black` 关键字，除白名单外的任何命中都会导致 `pnpm check:colors` 失败（exit code 1）。白名单仅允许：
  - `src/theme.tsx`（主题 swatch 元数据）
  - `src/themes.css`（主题原始色值）
  - `src/shell/tokens.css`（token 定义）
  - `src/design/preview.css`（设计稿参考）
  其他业务文件必须使用 `var(--lp-*)` 语义变量。
- **主题扩展方式**：新增主题需同时在 `src/theme.tsx` 的 `THEMES` 数组、`src/shell/tokens.css` 的 `[data-theme=...]` 块、`src/themes.css` 的对应块三者保持一致，否则运行时无法渲染。
- **语义变量优先**：业务组件样式不得直接写颜色值，应消费 `--lp-*` 变量；主题差异完全由 CSS 变量提供，组件不感知具体主题。
- **响应式断点**：全仓统一使用 `1279px`（平板/窄桌面）、`960px`（内容页/设置页两列变单列）、`720px`（手机抽屉模式）三个断点，避免随意新增断点。
- **字体**：正文使用 Google Fonts 的 `IBM Plex Sans`（加 `PingFang SC`/`Microsoft YaHei` 回退），代码使用 `IBM Plex Mono`，均通过 `--font`/`--mono` 暴露给组件。
- **构建产物**：Vite 同时产出 Tauri 桌面端与 Web 端两套构建（`build` 与 `build:web`），但样式体系共用同一份 CSS，主题切换逻辑对两端一致。
