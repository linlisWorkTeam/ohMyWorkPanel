import { useRef, useState } from "react";
import { ButtonGroup, UiButton } from "../components/ui";
import { api } from "../api";

type Decision = "approved" | "rejected";
type Target =
  | { kind: "review"; runId: string }
  | { kind: "goal"; goalId: string; decisionId: string };

export function ReviewActions({
  target,
  onSettled,
}: {
  target: Target;
  onSettled: (ok: boolean) => void;
}) {
  const [decision, setDecision] = useState<Decision | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const lockRef = useRef(false);

  const confirm = async () => {
    if (!decision || lockRef.current) return;
    lockRef.current = true;
    setSubmitting(true);
    let ok: boolean;
    try {
      if (target.kind === "review") {
        await api.setRunReview(target.runId, decision);
      } else {
        await api.decideGoalAcceptance({
          goalId: target.goalId,
          decisionId: target.decisionId,
          decision: decision === "approved" ? "accept" : "return",
        });
      }
      ok = true;
    } catch {
      ok = false;
    }
    onSettled(ok);
  };

  if (decision) {
    return (
      <div>
        <p>确认{decision === "approved" ? "批准" : "拒绝"}这次交付？</p>
        {target.kind === "goal" && (
          <p>{decision === "approved" ? "通过后目标将完成。" : "退回后目标将暂停。"}</p>
        )}
        <p>{target.kind === "review" ? target.runId : target.goalId}</p>
        <ButtonGroup align="start">
          <UiButton disabled={submitting} onClick={confirm}>
            {decision === "approved" ? "确认批准" : "确认拒绝"}
          </UiButton>
          <UiButton disabled={submitting} onClick={() => setDecision(null)}>
            取消
          </UiButton>
        </ButtonGroup>
      </div>
    );
  }

  return (
    <ButtonGroup align="start">
      <UiButton disabled={submitting} onClick={() => setDecision("approved")}>
        批准
      </UiButton>
      <UiButton disabled={submitting} onClick={() => setDecision("rejected")}>
        拒绝
      </UiButton>
    </ButtonGroup>
  );
}
