export type Profile = { nickname: string; avatar: string | null };
export type MemberProfile = Profile & { memberId: string };

const pngPrefix = "data:image/png;base64,";
const pngSignature = "\x89PNG\r\n\x1a\n";
const maxBytes = 32 * 1024;

export function checkedAvatar(value: string): string {
  const invalid = new Error("头像必须为 64 × 64 的 PNG，大小不超过 32 KiB。");
  if (!value.startsWith(pngPrefix) || value.length > pngPrefix.length + Math.ceil(maxBytes / 3) * 4) throw invalid;
  const data = value.slice(pngPrefix.length);
  let bytes: string;
  try {
    bytes = atob(data);
  } catch {
    throw invalid;
  }
  if (bytes.length > maxBytes || btoa(bytes) !== data || !bytes.startsWith(pngSignature)
    || bytes.slice(12, 24) !== "IHDR\x00\x00\x00@\x00\x00\x00@") throw invalid;
  return value;
}

// Project both outgoing and incoming fields. Only locally encoded PNG URLs may reach an image element.
export function checkedProfile({ nickname, avatar }: Profile): Profile {
  if (/\p{Cc}/u.test(nickname) || Array.from(nickname.trim()).length > 32) {
    throw new Error("昵称最多 32 个字符，不能包含控制字符。");
  }
  return { nickname: nickname.trim(), avatar: avatar === null ? null : checkedAvatar(avatar) };
}

export async function prepareAvatar(file: Blob): Promise<string> {
  if (!file.size || file.size > 5 * 1024 * 1024) throw new Error("请选择不超过 5 MiB 的图片。");
  const header = String.fromCharCode(...new Uint8Array(await file.slice(0, 12).arrayBuffer()));
  const matches = (file.type === "image/png" && header.startsWith(pngSignature))
    || (file.type === "image/jpeg" && header.startsWith("\xff\xd8\xff"))
    || (file.type === "image/webp" && header.startsWith("RIFF") && header.slice(8) === "WEBP");
  if (!matches) throw new Error("请选择 PNG、JPEG 或 WebP 图片。");
  const bitmap = await createImageBitmap(file);
  try {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 64;
    const context = canvas.getContext("2d");
    if (!context) throw new Error("无法预览图片。");
    const side = Math.min(bitmap.width, bitmap.height);
    context.drawImage(bitmap, (bitmap.width - side) / 2, (bitmap.height - side) / 2, side, side, 0, 0, 64, 64);
    return checkedAvatar(canvas.toDataURL("image/png"));
  } finally {
    bitmap.close();
  }
}
