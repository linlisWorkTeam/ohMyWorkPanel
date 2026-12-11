import { useState } from "react";
import { api } from "../api";
import { UiButton } from "../components/ui/ButtonGroup";
import { verifyAttachment, type DeliveryAttachment } from "./deliveries";
import "./deliveries.css";

export function DeliveryAttachments({ groupId, messageId, attachments }: {
  groupId: string;
  messageId: string;
  attachments: DeliveryAttachment[];
}) {
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  async function download(attachment: DeliveryAttachment) {
    setBusy(attachment.id);
    setError(null);
    try {
      const blob = await api.downloadMessageAttachment(groupId, messageId, attachment.id);
      await verifyAttachment(blob, attachment);
      const url = URL.createObjectURL(blob);
      const link = document.createElement("a");
      link.href = url;
      link.download = attachment.name;
      document.body.appendChild(link);
      link.click();
      link.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : "附件下载失败");
    } finally {
      setBusy(null);
    }
  }
  if (!attachments.length) return null;
  return <div className="delivery-attachments" aria-label="消息附件">
    {attachments.map((attachment) => <div className="delivery-attachment" key={attachment.id}>
      <div><strong>{attachment.name}</strong><small title={`SHA-256: ${attachment.sha256}`}>
        {Math.max(1, Math.ceil(attachment.size / 1024)).toLocaleString()} KB · SHA-256 {attachment.sha256.slice(0, 12)}…
      </small></div>
      <UiButton disabled={busy !== null} onClick={() => void download(attachment)}>
        {busy === attachment.id ? "校验下载中…" : "下载"}
      </UiButton>
    </div>)}
    {error && <p role="alert">{error}</p>}
  </div>;
}
