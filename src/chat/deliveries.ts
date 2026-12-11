export interface DeliveryAttachment {
  id: string;
  name: string;
  size: number;
  sha256: string;
}

export function parseAttachments(value: unknown): DeliveryAttachment[] {
  if (!Array.isArray(value)) return [];
  return value.filter((item): item is DeliveryAttachment => (
    item != null && typeof item === "object"
    && typeof item.id === "string" && /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(item.id)
    && typeof item.name === "string" && item.name.length > 0
    && typeof item.size === "number" && Number.isSafeInteger(item.size) && item.size >= 0
    && typeof item.sha256 === "string" && /^[0-9a-f]{64}$/.test(item.sha256)
  )).slice(0, 20);
}

export async function verifyAttachment(blob: Blob, attachment: DeliveryAttachment): Promise<void> {
  if (blob.size !== attachment.size) throw new Error("附件长度校验失败，请重新下载");
  if (!crypto.subtle) throw new Error("当前连接无法校验附件，请使用 HTTPS 或本机页面重试");
  const hash = await crypto.subtle.digest("SHA-256", await blob.arrayBuffer());
  const actual = Array.from(new Uint8Array(hash), (byte) => byte.toString(16).padStart(2, "0")).join("");
  if (actual !== attachment.sha256) throw new Error("附件 SHA-256 校验失败，请重新下载");
}
