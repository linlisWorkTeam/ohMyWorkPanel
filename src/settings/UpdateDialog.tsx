import { useRef, useState } from "react";
import { createPortal } from "react-dom";
import { api } from "../api";
import type { UpdateCheckResult } from "../types";
import { ButtonGroup, Modal, UiButton } from "../components/ui";
import { installOffer, packageOrigin } from "./updateDiscovery";
import "./update.css";

export function UpdateDialog({ offer, close }: { offer: UpdateCheckResult; close: () => void }) {
  const pending = useRef(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const origin = packageOrigin(offer);
  const dismiss = () => { if (!pending.current) close(); };

  async function install() {
    if (pending.current || !origin) return;
    pending.current = true;
    setBusy(true);
    try {
      await installOffer(offer, api);
      close();
    } catch (reason) {
      setError(typeof reason === "string" ? reason : "更新失败，请重新检查更新。");
    } finally {
      pending.current = false;
      setBusy(false);
    }
  }

  return createPortal(<Modal title="发现新版本" onClose={dismiss}>
    <div className="update-offer">
      <p>{offer.currentVersion} → <strong>{offer.latestVersion}</strong></p>
      {offer.notes && <p>{offer.notes}</p>}
      {origin ? <>
        <p>下载来源 · {origin}</p>
        <details><summary>查看 SHA-256</summary><code>{offer.sha256}</code></details>
        <p>确认后将下载并校验安装包。如有运行中的任务，会再次询问是否终止，然后退出面板并安装。</p>
      </> : <p role="alert">安装包地址或校验信息不完整，请重新检查更新。</p>}
      {error && <p role="alert">{error}</p>}
      <ButtonGroup align="stretch">
        <UiButton variant="primary" disabled={!origin || busy || !!error} onClick={() => void install()}>
          {busy ? "正在更新…" : "确认更新"}
        </UiButton>
        <UiButton disabled={busy} onClick={() => {
          if (pending.current) return;
          try {
            if (offer.latestVersion) localStorage.setItem("updateIgnored", offer.latestVersion);
            close();
          } catch {
            setError("无法保存忽略记录，可选择稍后。");
          }
        }}>忽略此版本</UiButton>
        <UiButton disabled={busy} onClick={dismiss}>稍后</UiButton>
      </ButtonGroup>
    </div>
  </Modal>, document.body);
}
