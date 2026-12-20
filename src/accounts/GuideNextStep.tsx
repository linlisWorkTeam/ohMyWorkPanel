import { useContext, useState } from "react";
import { createPortal } from "react-dom";
import { ButtonGroup, Modal, UiButton } from "../components/ui";
import type { Member } from "../types";
import { DesktopGuide } from "./desktopSetup";

type Props = {
  members: Member[];
  adminId?: string | null;
  allowDraft: boolean;
  fill: (text: string) => void;
  onCreate: () => void;
};

export function GuideNextStep({ members, adminId, allowDraft, fill, onCreate }: Props) {
  const guide = useContext(DesktopGuide);
  const [demo, setDemo] = useState<"queue" | "delegate" | null>(null);
  if (!guide) return null;
  const workers = members.filter(m => m.isActive && m.kind === "agent");
  const manager = workers.find(m => m.id === adminId);
  const lead = manager ?? workers[0];
  const person = lead ?? members.find(m => m.isActive && m.kind === "chatbot");
  const planner = lead?.displayName ?? "示例管理员";
  const reviewer = workers.find(m => m.id !== lead?.id)?.displayName ?? "示例审查员";
  const close = () => setDemo(null);

  return <div className="desktop-guide-next">
    <span>用 @ 提及成员开始对话。{guide.access === "chat" ? "配置可用的 CLI 后即可创建项目群。" : "要在本地目录协作，请创建项目群。"}</span>
    <UiButton type="button" onClick={() => setDemo("queue")}>协作演示</UiButton>
    {guide.access === "chat"
      ? <UiButton variant="primary" disabled={guide.saving} onClick={guide.resume}>继续配置</UiButton>
      : <UiButton variant="primary" onClick={onCreate}>创建项目群</UiButton>}
    {guide.error && <span role="alert">{guide.error}</span>}
    {demo && createPortal(<Modal title="认识协作与委派" onClose={close}>
      <div className="guide-demo">
        <p>这是项目群的操作示例，不会发送消息或调用模型。{workers.length < 2 && "示例角色不会加入当前群。"}</p>
        <ButtonGroup align="start">
          <UiButton aria-pressed={demo === "queue"} onClick={() => setDemo("queue")}>顺序派发</UiButton>
          <UiButton aria-pressed={demo === "delegate"} onClick={() => setDemo("delegate")}>管理员委派</UiButton>
        </ButtonGroup>
        <div aria-live="polite">
          {demo === "queue" ? <>
            <p>你发送「@{planner} @{reviewer} 请分别提出登录页改进建议」。</p>
            <ol>
              <li>任务按提及顺序排队。{planner} 先执行，{reviewer} 等待。</li>
              <li>前一项成功后，{reviewer} 收到同一条用户原文。若要读到前一项的结果，需要结构化交接。</li>
            </ol>
          </> : <>
            <p>你发送「请改进登录页并安排复核」，不指定成员。</p>
            <ol>
              <li>管理员 {planner} 自主决定是否拆分任务。</li>
              <li>如果决定委派，管理员可以请 {reviewer} 复核，委派任务自动关联上游结果。</li>
              <li>管理员收到反馈后汇总改动和验证结果，向你答复。</li>
            </ol>
          </>}
        </div>
        {person && <p>{allowDraft
          ? <>可以先向 @{person.displayName} 问好。填入后，点击发送才会发出。</>
          : "请先处理已有草稿、引用或正在发送的消息。"}</p>}
        <ButtonGroup>
          <UiButton onClick={close}>关闭演示</UiButton>
          <UiButton variant="primary" disabled={!person || !allowDraft} onClick={() => {
            if (person && allowDraft) {
              fill(`@${person.displayName} 介绍一下你能做什么。`);
              close();
            }
          }}>填入问候草稿</UiButton>
        </ButtonGroup>
      </div>
    </Modal>, document.body)}
  </div>;
}
