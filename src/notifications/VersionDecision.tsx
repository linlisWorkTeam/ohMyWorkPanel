import { useRef, useState } from "react"
import type { Acceptance } from "../types"
import { Report, Entries } from "../workflow/VersionAcceptance"
import { api } from "../api"
import { ButtonGroup, UiButton, FormField } from "../components/ui"

interface Props {
  record: Acceptance
  senderMemberId: string
  onSettled: (ok: boolean) => void
}

type Mode = "idle" | "approve" | "reject"

export function VersionDecision({ record, senderMemberId, onSettled }: Props) {
  const [mode, setMode] = useState<Mode>("idle")
  const [reason, setReason] = useState("")
  const [busy, setBusy] = useState(false)
  const busyRef = useRef(false)

  const trimmed = reason.trim()
  const count = Array.from(trimmed).length
  const reasonValid = count >= 1 && count <= 2000
  const actionable = record.status === "pending" && !!senderMemberId && !!record.reportId

  const submit = async (action: "approve" | "reject") => {
    if (busyRef.current) return
    if (!actionable) return
    if (action === "reject" && !reasonValid) return
    busyRef.current = true
    setBusy(true)
    try {
      await api.decideVersionAcceptance(record.versionId, {
        action,
        reportId: record.reportId,
        senderMemberId,
        reason: action === "reject" ? trimmed : undefined,
      })
    } catch {
      onSettled(false);
      return;
    }
    onSettled(true);
  }

  const cancel = () => {
    setMode("idle")
    setReason("")
  }

  return (
    <div>
      <Report report={record.report} />
      <p>{record.reason}</p>
      <dl>
        <dt>交付问题</dt><dd><Entries items={record.report.problems} empty="未记录" /></dd>
        <dt>预验收问题</dt><dd><Entries items={record.issues} empty="未记录" /></dd>
        <dt>风险</dt><dd><Entries items={record.risks} empty="未记录" /></dd>
      </dl>
      {!actionable ? null : mode === "idle" ? (
        <ButtonGroup>
          <UiButton disabled={busy} onClick={() => setMode("approve")}>批准</UiButton>
          <UiButton disabled={busy} onClick={() => setMode("reject")}>拒绝</UiButton>
        </ButtonGroup>
      ) : mode === "approve" ? (
        <div>
          <p>通过终验后仍需手动发布。</p>
          <ButtonGroup>
            <UiButton disabled={busy} onClick={() => submit("approve")}>确认批准</UiButton>
            <UiButton disabled={busy} onClick={cancel}>取消</UiButton>
          </ButtonGroup>
        </div>
      ) : (
        <div>
          <FormField label="驳回原因">
            <textarea
              value={reason}
              disabled={busy}
              onChange={(e) => setReason(e.target.value)}
            />
          </FormField>
          <ButtonGroup>
            <UiButton disabled={busy || !reasonValid} onClick={() => submit("reject")}>确认拒绝</UiButton>
            <UiButton disabled={busy} onClick={cancel}>取消</UiButton>
          </ButtonGroup>
        </div>
      )}
    </div>
  )
}
