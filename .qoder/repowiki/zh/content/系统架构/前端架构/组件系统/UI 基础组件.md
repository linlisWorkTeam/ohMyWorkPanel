# UI 基础组件

<cite>
**本文引用的文件**   
- [Badge.tsx](file://src/components/ui/Badge.tsx)
- [ButtonGroup.tsx](file://src/components/ui/ButtonGroup.tsx)
- [Modal.tsx](file://src/components/ui/Modal.tsx)
- [FormField.tsx](file://src/components/ui/FormField.tsx)
- [Toast.tsx](file://src/components/ui/Toast.tsx)
- [index.ts](file://src/components/ui/index.ts)
- [ui.css](file://src/components/ui/ui.css)
</cite>

## 目录
1. [简介](#简介)
2. [项目结构](#项目结构)
3. [核心组件总览](#核心组件总览)
4. [架构总览](#架构总览)
5. [组件详细分析](#组件详细分析)
6. [依赖关系与组合模式](#依赖关系与组合模式)
7. [样式定制与设计令牌](#样式定制与设计令牌)
8. [可访问性支持](#可访问性支持)
9. [使用示例与最佳实践](#使用示例与最佳实践)
10. [常见问题与排错](#常见问题与排错)
11. [性能与可维护性建议](#性能与可维护性建议)
12. [结论](#结论)

## 简介
本文件面向 UI 基础组件的设计与实现，聚焦以下核心组件：Badge（徽章）、ButtonGroup（按钮组）、Modal（模态框）、FormField（表单字段）、Toast（提示消息）。文档从 Props 接口、事件处理机制、样式定制选项、可访问性支持、组件间依赖与组合模式等维度进行系统化说明，并给出使用示例、最佳实践和常见问题解决方案。目标是帮助开发者快速理解并正确使用这些基础组件，同时保证一致的可访问性与视觉体验。

## 项目结构
UI 基础组件位于 src/components/ui 目录下，采用“按功能拆分 + 统一导出”的组织方式：
- 每个组件独立为 .tsx 文件，定义类型与渲染逻辑
- 通过 index.ts 统一对外暴露组件与类型
- ui.css 集中管理组件样式，基于设计令牌变量实现主题化

```mermaid
graph TB
subgraph "UI 基础组件"
Badge["Badge.tsx"]
ButtonGroup["ButtonGroup.tsx"]
Modal["Modal.tsx"]
FormField["FormField.tsx"]
Toast["Toast.tsx"]
Index["index.ts"]
Styles["ui.css"]
end
Index --> Badge
Index --> ButtonGroup
Index --> Modal
Index --> FormField
Index --> Toast
Badge --> Styles
ButtonGroup --> Styles
Modal --> Styles
FormField --> Styles
Toast --> Styles
```

**图表来源**
- [index.ts:1-19](file://src/components/ui/index.ts#L1-L19)
- [ui.css:1-247](file://src/components/ui/ui.css#L1-L247)

**章节来源**
- [index.ts:1-19](file://src/components/ui/index.ts#L1-L19)

## 核心组件总览
- Badge：轻量状态标签，支持多种语义色调，用于强调或分类信息。
- ButtonGroup：按钮容器，提供对齐与拉伸布局；UiButton 是标准按钮实现，支持变体与尺寸。
- Modal：模态对话框，包含标题、关闭按钮、内容区域，具备键盘交互与焦点管理。
- FormField：表单字段包装器，自动关联 label、控件 id、提示文本与必填标记。
- Toast：轻提示消息，支持不同语义色调、堆叠显示与可关闭操作。

**章节来源**
- [Badge.tsx:1-14](file://src/components/ui/Badge.tsx#L1-L14)
- [ButtonGroup.tsx:1-21](file://src/components/ui/ButtonGroup.tsx#L1-L21)
- [Modal.tsx:1-50](file://src/components/ui/Modal.tsx#L1-L50)
- [FormField.tsx:1-35](file://src/components/ui/FormField.tsx#L1-L35)
- [Toast.tsx:1-25](file://src/components/ui/Toast.tsx#L1-L25)

## 架构总览
UI 基础组件遵循“无状态展示 + 样式驱动”的模式：
- 组件本身保持简单，Props 控制外观与行为
- 样式集中在 ui.css，通过 CSS 变量（设计令牌）实现主题化
- 组件之间松耦合，通过组合模式在业务页面中拼装复杂界面

```mermaid
graph LR
App["应用页面"] --> Badge
App --> ButtonGroup
App --> Modal
App --> FormField
App --> Toast
Badge -.-> Styles["ui.css"]
ButtonGroup -.-> Styles
Modal -.-> Styles
FormField -.-> Styles
Toast -.-> Styles
```

[此图为概念性架构图，不直接映射具体代码结构]

## 组件详细分析

### Badge（徽章）
- 作用：以简洁的标签形式展示状态或分类信息，支持中性、强调、成功、警告、危险等语义色调。
- Props 接口
  - children：标签内容
  - tone：语义色调，默认 neutral
  - className：自定义类名，可与内置类名叠加
  - 其他 HTMLAttributes：透传给 span 元素
- 事件处理：无内部事件，透传原生属性
- 样式定制：通过 tone 生成 is-{tone} 类名，结合 ui.css 中的 .ui-badge.is-* 规则
- 可访问性：作为纯展示元素，无需额外 ARIA；如需语义强调，可在上层容器添加 aria-label

```mermaid
classDiagram
class Badge {
+children
+tone
+className
+HTMLAttributes
}
```

**图表来源**
- [Badge.tsx:1-14](file://src/components/ui/Badge.tsx#L1-L14)

**章节来源**
- [Badge.tsx:1-14](file://src/components/ui/Badge.tsx#L1-L14)
- [ui.css:86-104](file://src/components/ui/ui.css#L86-L104)

### ButtonGroup（按钮组）与 UiButton（按钮）
- 作用：ButtonGroup 提供一组按钮的布局容器，支持 start/end/stretch 对齐；UiButton 提供标准按钮样式与交互。
- Props 接口
  - ButtonGroup
    - children：子按钮节点
    - align：对齐方式，默认 end
  - UiButton
    - variant：primary/secondary/danger
    - size：sm/md
    - className：自定义类名
    - 其他 ButtonHTMLAttributes：透传给 button 元素
- 事件处理：透传原生事件（如 onClick），由调用方处理
- 样式定制：通过 is-{align}、is-{variant}、is-{size} 类名控制布局与外观
- 可访问性：button 元素自带可访问性；禁用状态通过 :disabled 样式处理

```mermaid
classDiagram
class ButtonGroup {
+children
+align
}
class UiButton {
+variant
+size
+className
+ButtonHTMLAttributes
}
```

**图表来源**
- [ButtonGroup.tsx:1-21](file://src/components/ui/ButtonGroup.tsx#L1-L21)

**章节来源**
- [ButtonGroup.tsx:1-21](file://src/components/ui/ButtonGroup.tsx#L1-L21)
- [ui.css:60-84](file://src/components/ui/ui.css#L60-L84)

### Modal（模态框）
- 作用：提供模态对话框，包含标题、关闭按钮与内容区域，具备键盘与焦点管理。
- Props 接口
  - title：模态标题
  - children：模态内容
  - onClose：关闭回调
  - closeLabel：关闭按钮无障碍标签，默认“关闭弹窗”
- 事件处理
  - 点击关闭按钮触发 onClose
  - 按下 Escape 键触发 onClose
- 焦点管理
  - 打开时聚焦到 dialog 元素
  - 关闭时恢复之前聚焦的元素
- 可访问性
  - role="dialog"、aria-modal="true"、aria-labelledby 指向标题 id
  - 关闭按钮带 aria-label
- 样式定制：通过 .ui-modal、.ui-modal-header、.ui-modal-close 等类名控制

```mermaid
sequenceDiagram
participant User as "用户"
participant Modal as "Modal 组件"
participant DOM as "DOM"
User->>Modal : 打开模态
Modal->>DOM : 设置 focus 到 dialog
User->>Modal : 点击关闭按钮
Modal-->>User : 调用 onClose()
User->>Modal : 按下 Escape
Modal-->>User : 调用 onClose()
Modal->>DOM : 恢复之前聚焦元素
```

**图表来源**
- [Modal.tsx:1-50](file://src/components/ui/Modal.tsx#L1-L50)

**章节来源**
- [Modal.tsx:1-50](file://src/components/ui/Modal.tsx#L1-L50)
- [ui.css:1-26](file://src/components/ui/ui.css#L1-L26)

### FormField（表单字段）
- 作用：封装 label、控件、提示与必填标记，自动建立关联关系。
- Props 接口
  - label：字段标签文本
  - children：表单控件（input/select/textarea 等）
  - hint：辅助提示文本
  - required：是否必填
  - htmlFor：控件 id（可选，未提供则自动生成）
- 事件处理：透传控件原生事件
- 可访问性
  - label 的 htmlFor 与控件 id 关联
  - 提示文本通过 aria-describedby 关联到控件
  - 必填标记使用 aria-hidden 避免重复朗读
- 样式定制：通过 .ui-form-field、.ui-form-control、.ui-form-hint、.ui-form-required 等类名控制

```mermaid
flowchart TD
Start(["FormField 渲染"]) --> GenId["生成或接收 controlId"]
GenId --> CloneChild["克隆子控件并注入 id 与 aria-describedby"]
CloneChild --> RenderLabel["渲染 label 与必填标记"]
RenderLabel --> RenderControl["渲染控件"]
RenderControl --> RenderHint{"是否存在 hint?"}
RenderHint --> |是| ShowHint["渲染提示文本并关联 id"]
RenderHint --> |否| End(["完成"])
ShowHint --> End
```

**图表来源**
- [FormField.tsx:1-35](file://src/components/ui/FormField.tsx#L1-L35)

**章节来源**
- [FormField.tsx:1-35](file://src/components/ui/FormField.tsx#L1-L35)
- [ui.css:28-58](file://src/components/ui/ui.css#L28-L58)

### Toast（提示消息）
- 作用：展示轻提示消息，支持语义色调、堆叠显示与手动关闭。
- Props 接口
  - children：提示内容
  - tone：neutral/success/warning/danger
  - onClose：关闭回调（可选）
  - stacked：是否堆叠显示（影响定位）
- 事件处理：点击关闭按钮触发 onClose
- 可访问性
  - danger 色调使用 role="alert" 与 aria-live="assertive"
  - 其他色调使用 role="status" 与 aria-live="polite"
- 样式定制：通过 .ui-toast、.is-{tone}、.is-stacked 等类名控制

```mermaid
flowchart TD
Start(["Toast 渲染"]) --> CheckTone{"tone 是否为 danger?"}
CheckTone --> |是| SetAlert["role=alert, aria-live=assertive"]
CheckTone --> |否| SetStatus["role=status, aria-live=polite"]
SetAlert --> RenderContent["渲染内容与关闭按钮(可选)"]
SetStatus --> RenderContent
RenderContent --> End(["完成"])
```

**图表来源**
- [Toast.tsx:1-25](file://src/components/ui/Toast.tsx#L1-L25)

**章节来源**
- [Toast.tsx:1-25](file://src/components/ui/Toast.tsx#L1-L25)
- [ui.css:106-116](file://src/components/ui/ui.css#L106-L116)

## 依赖关系与组合模式
- 组件间依赖
  - 所有组件均依赖 ui.css 提供的样式类
  - 组件之间无直接导入依赖，保持低耦合
- 组合模式
  - ButtonGroup 包裹多个 UiButton，形成工具栏或操作区
  - FormField 包裹原生表单控件，增强可访问性与一致性
  - Modal 可包含任意 children，常用于承载复杂表单或确认流程
  - Toast 通常由业务层管理生命周期，配合业务事件展示

```mermaid
graph TB
ButtonGroup --> UiButton
FormField --> InputOrSelect["原生表单控件"]
Modal --> AnyChildren["任意内容(children)"]
Toast --> BusinessLayer["业务层管理生命周期"]
```

[此图为概念性组合图，不直接映射具体代码结构]

**章节来源**
- [ButtonGroup.tsx:1-21](file://src/components/ui/ButtonGroup.tsx#L1-L21)
- [FormField.tsx:1-35](file://src/components/ui/FormField.tsx#L1-L35)
- [Modal.tsx:1-50](file://src/components/ui/Modal.tsx#L1-L50)
- [Toast.tsx:1-25](file://src/components/ui/Toast.tsx#L1-L25)

## 样式定制与设计令牌
- 设计令牌
  - 颜色：--lp-accent、--lp-error、--lp-success、--lp-warn、--lp-text-primary、--lp-text-secondary、--lp-text-tertiary、--lp-text-invert
  - 背景：--lp-bg-app、--lp-bg-panel、--lp-bg-elev、--lp-bg-overlay、--lp-bg-hover、--lp-disabled-bg
  - 边框：--lp-border-l1、--lp-border-l2
  - 圆角：--lp-radius-sm、--lp-radius-md、--lp-radius-lg
  - 阴影：--lp-shadow
  - 焦点环：--lp-ring
- 组件样式要点
  - Badge：.ui-badge 与 .is-{tone} 控制颜色与边框
  - ButtonGroup：.ui-button-group 与 .is-{align} 控制布局；.ui-button 与 .is-{variant}、.is-{size} 控制外观
  - Modal：.ui-modal、.ui-modal-header、.ui-modal-close 控制结构与交互反馈
  - FormField：.ui-form-field、.ui-form-control、.ui-form-hint、.ui-form-required 控制表单布局与提示
  - Toast：.ui-toast 与 .is-{tone}、.is-stacked 控制提示外观与定位
- 响应式适配
  - 移动端 modal 底部对齐、toast 全宽显示、按钮组纵向排列
  - 触摸设备最小触控高度 44px

**章节来源**
- [ui.css:1-247](file://src/components/ui/ui.css#L1-L247)

## 可访问性支持
- Modal
  - role="dialog"、aria-modal="true"、aria-labelledby 指向标题
  - 关闭按钮 aria-label
  - 键盘支持：Escape 关闭，焦点进入 dialog，关闭后恢复原焦点
- FormField
  - label 与控件 id 关联
  - 提示文本通过 aria-describedby 关联
  - 必填标记 aria-hidden 避免重复朗读
- Toast
  - danger 使用 alert 与 assertive，其他使用 status 与 polite
- ButtonGroup/UiButton
  - button 元素原生可访问性，禁用状态样式明确
- Badge
  - 纯展示元素，无需额外 ARIA；如需语义强调，在上层容器添加 aria-label

**章节来源**
- [Modal.tsx:1-50](file://src/components/ui/Modal.tsx#L1-L50)
- [FormField.tsx:1-35](file://src/components/ui/FormField.tsx#L1-L35)
- [Toast.tsx:1-25](file://src/components/ui/Toast.tsx#L1-L25)

## 使用示例与最佳实践
- Badge
  - 使用场景：状态标签、分类标签
  - 最佳实践：根据语义选择 tone；必要时在外层容器添加 aria-label 描述上下文
- ButtonGroup 与 UiButton
  - 使用场景：工具栏、操作区
  - 最佳实践：使用 align="stretch" 在移动端获得更好的触控体验；danger 变体仅用于破坏性操作
- Modal
  - 使用场景：确认对话框、编辑面板
  - 最佳实践：确保 onClose 能正确清理状态；title 应清晰表达意图；closeLabel 提供明确的无障碍标签
- FormField
  - 使用场景：表单输入、选择、文本域
  - 最佳实践：始终提供 label；hint 用于补充说明；required 与后端校验保持一致
- Toast
  - 使用场景：成功/失败/警告提示
  - 最佳实践：danger 提示使用 assertive；非危险提示使用 polite；必要时提供 onClose 让用户主动关闭

[本节为通用指导，不直接分析具体文件]

## 常见问题与排错
- Modal 无法关闭
  - 检查 onClose 是否正确传递且未被覆盖
  - 确认 Escape 键监听未被其他全局监听拦截
- FormField 提示不可读
  - 检查 hint 是否传入且 aria-describedby 是否正确关联
  - 确认控件 id 与 label htmlFor 一致
- Toast 不显示或位置异常
  - 检查 stacked 是否导致定位冲突
  - 确认外层容器未覆盖 toast 层级
- ButtonGroup 对齐不符合预期
  - 检查 align 值是否为 start/end/stretch
  - 移动端注意 is-stretch 会纵向排列按钮

**章节来源**
- [Modal.tsx:1-50](file://src/components/ui/Modal.tsx#L1-L50)
- [FormField.tsx:1-35](file://src/components/ui/FormField.tsx#L1-L35)
- [Toast.tsx:1-25](file://src/components/ui/Toast.tsx#L1-L25)
- [ButtonGroup.tsx:1-21](file://src/components/ui/ButtonGroup.tsx#L1-L21)

## 性能与可维护性建议
- 组件保持无状态与简单渲染，避免不必要的重渲染
- 样式集中管理，优先使用设计令牌变量，减少硬编码
- 组合优于继承：通过 ButtonGroup、FormField 等容器组件拼装复杂界面
- 可访问性内建：尽量复用组件内置的 ARIA 与键盘交互，减少重复实现

[本节为通用指导，不直接分析具体文件]

## 结论
UI 基础组件以简洁的 Props 接口、清晰的样式约定与完善的可访问性支持，为应用提供了稳定一致的构建块。通过 Badge、ButtonGroup、Modal、FormField、Toast 的组合，可以快速搭建出符合设计与无障碍要求的界面。建议在业务页面中严格遵循组件的最佳实践，充分利用设计令牌与响应式样式，确保跨设备的一致体验。