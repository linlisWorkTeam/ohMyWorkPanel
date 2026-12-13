import { useEffect, useRef, useState, type ReactNode } from "react";
import { UiButton } from "../components/ui";
import type { permissionSession, WritePermission } from "./permissionSession";
import "./panelTools.css";

export type PermissionFormProps<Value> = {
  initial: Value;
  notice?: string;
  busy?: boolean;
  save: (value: Value) => void;
  cancel: () => void;
};

export function PermissionEditor<Value extends object, Input>({ label, create, busy, update, form }: {
  label: "面板工具权限" | "CLI 限制";
  create: () => ReturnType<typeof permissionSession<Value, Input>>;
  busy?: boolean;
  update: WritePermission<Value, Input>;
  form: (props: PermissionFormProps<Value>) => ReactNode;
}) {
  const [session] = useState(create);
  const [initial, setInitial] = useState<Value>();
  const [loading, setLoading] = useState(false);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState("");
  const submitting = useRef(false);
  useEffect(() => session.cancel, [session]);

  async function edit(conflict = false) {
    setSaved(false);
    setError("");
    setLoading(true);
    try {
      const data = await session.open();
      if (!data) return;
      if (conflict) setError("权限已被其他窗口更改。已读取最新权限，请重新选择并确认。");
      setInitial(data);
    } catch {
      setError(`无法读取完整的${label}，请检查权限和网络后重试。`);
    }
    setLoading(false);
  }

  function cancel() {
    setError("");
    session.cancel();
    setInitial(undefined);
    setLoading(false);
  }

  async function save(value: Value) {
    if (busy || submitting.current) return;
    submitting.current = true;
    try {
      const result = await session.save(value, update);
      if (!result) return;
      if (result === "conflict") {
        setInitial(undefined);
        await edit(true);
        return;
      }
      setSaved(true);
    } catch {
      setError(`无法确认保存结果，请重新读取${label}。`);
    } finally {
      submitting.current = false;
    }
    setInitial(undefined);
  }

  if (initial) return form({ initial, notice: error, busy, save, cancel });
  return <div className="panel-tools">
    {loading ? <>
      <span role="status">正在读取{label}…</span>
      <UiButton type="button" onClick={cancel}>取消</UiButton>
    </> : <UiButton type="button" disabled={busy} onClick={() => void edit()}>
        {label === "CLI 限制" ? "配置 CLI 限制" : "配置面板工具"}
      </UiButton>}
    {error && <p role="alert">{error}</p>}
    {saved && <p role="status">{label}已保存。</p>}
  </div>;
}
