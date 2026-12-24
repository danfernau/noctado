import react from "@vitejs/plugin-react";
import { type Plugin, defineConfig } from "vite";

/** Invented messages instead of the Rust side. Never part of the app: only with `--mode demo`. */
const demo: Plugin = {
  name: "demo",
  transformIndexHtml: () => [{ tag: "script", attrs: { type: "module", src: "/demo/backend.ts" }, injectTo: "head-prepend" }],
};

export default defineConfig(({ mode }) => ({
  plugins: [react(), mode === "demo" && demo],
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**"] } },
  build: { target: "safari16" },
}));
