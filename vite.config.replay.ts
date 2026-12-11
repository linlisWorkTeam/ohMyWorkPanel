import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { fileURLToPath } from "node:url";

const path = (value: string) => fileURLToPath(new URL(value, import.meta.url));

export default defineConfig({
  root: path("./src/extensions/replay/standalone/"),
  base: "./",
  publicDir: false,
  plugins: [react()],
  build: {
    outDir: path("./dist/replay/"),
    emptyOutDir: true,
    modulePreload: { polyfill: false },
  },
});
