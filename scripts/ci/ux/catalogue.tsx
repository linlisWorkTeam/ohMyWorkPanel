import { createRoot } from "react-dom/client";
import { ThemeProvider } from "../../../src/theme";
import "../../../src/shell/tokens.css";
import "../../../src/styles.css";
import "../../../src/themes.css";
import "../../../src/components/ui/ui.css";
import { WorkbenchCatalogue } from "../../../src/components/ui/WorkbenchCatalogue";

createRoot(document.getElementById("root")!).render(<ThemeProvider><WorkbenchCatalogue /></ThemeProvider>);
