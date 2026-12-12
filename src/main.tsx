import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { DesktopStartup } from "./accounts/DesktopStartup";
import { App } from "./App";
import { requiresAuth } from "./api";
import { ThemeProvider } from "./theme";
import "./shell/tokens.css";
import "./styles.css";
import "./themes.css";
import "./components/ui/ui.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ThemeProvider>
      {requiresAuth ? <App /> : <DesktopStartup><App /></DesktopStartup>}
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
