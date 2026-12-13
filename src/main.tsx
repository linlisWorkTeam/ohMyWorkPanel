import { StrictMode, useCallback, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { flushSync } from "react-dom";
import { DesktopStartup } from "./accounts/DesktopStartup";
import { App } from "./App";
import { onUnauthorized, requiresAuth } from "./api";
import { ThemeProvider } from "./theme";
import "./shell/tokens.css";
import "./styles.css";
import "./themes.css";
import "./components/ui/ui.css";

// Remount the workspace to discard private state and isolate late effects from the next login.
function WebApp() {
  const [session, setSession] = useState({ id: 0, notice: null as string | null, afterDeparture: false });
  const reset = useCallback((notice: string | null) => {
    setSession(previous => ({ id: previous.id + 1, notice, afterDeparture: false }));
  }, []);
  useEffect(() => onUnauthorized(() => reset("登录已失效，请重新登录")), [reset]);
  const resetWorkspace = useCallback(() => {
    // Keep the token, but detach pending group requests and draft effects immediately.
    flushSync(() => setSession(previous => ({ id: previous.id + 1, notice: null, afterDeparture: true })));
  }, []);
  return <App key={session.id} loginNotice={session.notice} onSignOut={reset}
    afterDeparture={session.afterDeparture} resetWorkspace={resetWorkspace} />;
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ThemeProvider>
      {requiresAuth ? <WebApp /> : <DesktopStartup><App /></DesktopStartup>}
    </ThemeProvider>
  </StrictMode>,
);

// PWA SW only for web builds (api-web sets requiresAuth=true; Tauri desktop does not).
if (requiresAuth && "serviceWorker" in navigator) {
  window.addEventListener("load", () => {
    void navigator.serviceWorker.register("/sw.js").catch(() => {
      /* registration best-effort */
    });
  });
}
