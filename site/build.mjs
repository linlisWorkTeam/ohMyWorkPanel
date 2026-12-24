// Run from the repository root. Only the public homepage and demo enter Pages.
import { build } from "vite";
import react from "@vitejs/plugin-react";
import { copyFile, writeFile } from "node:fs/promises";
import { resolve } from "node:path";

const out = resolve("output/pages");
await build({
  root: resolve("site/prototype"),
  base: "./",
  configFile: false, publicDir: false, envDir: false,
  plugins: [{
    name: "offline-design",
    enforce: "pre",
    transform(code, id) {
      if (id.endsWith("/src/design/preview.css")) return code.replace(/^@import url\(.*$/m, "");
    },
  }, react()],
  build: { outDir: resolve(out, "prototype"), emptyOutDir: true, modulePreload: false },
});
await copyFile("site/index.html", resolve(out, "index.html"));
await writeFile(resolve(out, ".nojekyll"), "");
