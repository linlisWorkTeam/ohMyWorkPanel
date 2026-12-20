import { useState } from "react";
import { useTheme } from "../../theme";
import { Badge, ButtonGroup, FormField, IconButton, Modal, PageHeader, PageSection,
  PageShell, ProductName, ResponsiveGrid, UiButton } from "./index";
import "./catalogue.css";

const tones = [
  ["neutral", "待检测"], ["accent", "运行中"], ["success", "已审阅"],
  ["warning", "待核对"], ["danger", "执行失败"],
] as const;

/** Dev-only reference. The desktop and Web entry points never import the catalogue. */
export function WorkbenchCatalogue() {
  const { light, setTheme } = useTheme();
  const [show, setShow] = useState(false);
  const [example, setExample] = useState("工作台");
  const [group, setGroup] = useState("移动端体验优化");
  return <PageShell className="ui-catalogue">
    <div className="catalogue-brand">
      <ProductName />
      <UiButton type="button" onClick={() => setTheme(light ? "dark" : "light")}>
        {light ? "切换深色主题" : "切换浅色主题"}
      </UiButton>
    </div>
    <PageHeader title="工作台组件" description="用真实组件检查文字、状态和操作。这里的示例只在本页生效。" />
    <ResponsiveGrid variant="form">
      <PageSection title="信息层级">
        <div className="catalogue-sample">
          <strong>项目交付</strong>
          <p>先核对文件和测试记录，再决定是否批准。</p>
          <small>14:20 · 来自项目群</small>
        </div>
        <div className="catalogue-line">
          {tones.map(([tone, text]) => <Badge tone={tone} key={tone}>{text}</Badge>)}
        </div>
      </PageSection>
      <PageSection title="表单与动作">
        <FormField label="项目群名称" hint="示例名称只用于预览，不创建群。">
          <input value={group} onChange={e => setGroup(e.target.value)} />
        </FormField>
        <ButtonGroup align="start">
          <UiButton type="button" variant="primary" disabled={!group.trim()} onClick={() => setShow(true)}>预览</UiButton>
          <UiButton type="button" onClick={() => setGroup("")}>清空</UiButton>
          <UiButton type="button" disabled>不可用</UiButton>
        </ButtonGroup>
      </PageSection>
      <PageSection title="导航图标" description="图标保留可读名称和键盘焦点。">
        <div className="catalogue-line">
          {(["workspace", "chat", "box", "target", "book", "agents", "monitor", "settings"] as const)
            .map((icon, i) => {
              const label = ["工作台", "协作", "交付", "目标", "项目知识", "成员", "监控", "设置"][i];
              return <IconButton key={icon} label={label} icon={icon} aria-pressed={example === label} onClick={() => setExample(label)} />;
            })}
        </div>
        <p role="status">当前选择 · {example}</p>
      </PageSection>
      <PageSection title="状态示例" description="状态文字在两种主题下都要能读懂。">
        <div className="catalogue-sample">
          <Badge tone="warning">待核对</Badge>
          <p>运行已结束，未提供正文。请核对交付文件和测试记录。</p>
        </div>
      </PageSection>
    </ResponsiveGrid>
    {show && <Modal title="群名称预览" onClose={() => setShow(false)}>
      <p>{group}</p>
      <UiButton type="button" onClick={() => setShow(false)}>返回</UiButton>
    </Modal>}
  </PageShell>;
}
