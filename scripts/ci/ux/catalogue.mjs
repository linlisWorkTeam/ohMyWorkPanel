import { build } from "vite";
import react from "@vitejs/plugin-react";
import { join } from "node:path";

// One offline HTML file. No server, login, IPC bridge or repository permissions.
export async function buildCatalogue() {
  const bundle = await build({
    configFile: false, publicDir: false, logLevel: "error",
    plugins: [react()],
    build: { write: false, cssCodeSplit: false,
      rollupOptions: { input: join(import.meta.dirname, "catalogue.tsx"), output: { format: "iife" } } },
  });
  const code = bundle.output.find(part => part.type === "chunk" && part.isEntry)?.code;
  const css = bundle.output.find(part => part.fileName.endsWith(".css"))?.source;
  if (!code || !css) throw new Error("Incomplete UI catalogue build");
  const html = `<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>工作台组件 · ohMyWorkPanel</title><style>${css}</style>
<body><div id="root"></div><script>${code.replaceAll("</script", "<\\/script")}</script></body></html>`;
  return new Map([["index.html", { body: Buffer.from(html), contentType: "text/html; charset=utf-8" }]]);
}
