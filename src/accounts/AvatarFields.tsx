import { useState } from "react";
import { FormField, UiButton } from "../components/ui";
import { prepareAvatar } from "./profile";

export function useAvatarDraft(initial: string | null) {
  const [avatar, setAvatar] = useState(initial);
  const [preparing, setPreparing] = useState(false);
  const [invalid, setInvalid] = useState(false);

  function clear() {
    setAvatar(null);
    setInvalid(false);
  }
  async function upload(file: File) {
    setPreparing(true);
    setInvalid(false);
    try {
      setAvatar(await prepareAvatar(file));
    } catch {
      setInvalid(true);
    } finally {
      setPreparing(false);
    }
  }
  return { avatar, preparing, invalid, clear, upload };
}

export function AvatarFields({ draft, disabled, group = false, onChange }: {
  draft: ReturnType<typeof useAvatarDraft>;
  disabled: boolean;
  group?: boolean;
  onChange: () => void;
}) {
  const { avatar, preparing, invalid, clear, upload } = draft;
  const busy = disabled || preparing;
  return <>
    <div className="account-info">
      {avatar ? <img width={64} height={64} alt={group ? "群头像预览" : "头像预览"} src={avatar} /> : <span>默认头像</span>}
      <UiButton type="button" disabled={busy || (!avatar && !invalid)} onClick={() => { clear(); onChange(); }}>清除头像</UiButton>
    </div>
    <FormField label={group ? "上传群头像" : "上传头像"} hint="PNG、JPEG 或 WebP，最大 5 MiB。居中裁剪为 64 × 64 像素，保存后生效。">
      <input type="file" accept="image/png,image/jpeg,image/webp" disabled={busy} onChange={event => {
        const file = event.target.files?.[0];
        event.target.value = "";
        if (file) { onChange(); void upload(file); }
      }} />
    </FormField>
    {preparing && <span role="status">正在处理头像…</span>}
    {invalid && <span role="alert">无法读取图片。请选择不超过 5 MiB 的有效 PNG、JPEG 或 WebP 文件。</span>}
  </>;
}
