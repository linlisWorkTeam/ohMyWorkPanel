import { createRoot } from "react-dom/client";
import { ThemeProvider, useTheme } from "../../../theme";
import "../../../shell/tokens.css";
import "../../../styles.css";
import "../../../themes.css";
import "../../../components/ui/ui.css";
import { ReplayPanel } from "../ReplayPanel";
import { validateReplay } from "../format";
import demo from "./rsi.wpreplay.json";

const initial = new URLSearchParams(location.search).get("demo") === "rsi" ? validateReplay(demo) : undefined;

function Standalone() {
  const { theme, setTheme } = useTheme();
  return <ReplayPanel initial={initial} theme={theme} onTheme={setTheme} />;
}

createRoot(document.getElementById("root")!).render(<ThemeProvider><Standalone /></ThemeProvider>);
