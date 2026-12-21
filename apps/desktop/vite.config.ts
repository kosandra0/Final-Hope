import { fileURLToPath } from "node:url";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  // The update log (src/UpdateLog.tsx) reads CHANGELOG.md from the repository root.
  server: { host: "127.0.0.1", port: 1420, strictPort: true, fs: { allow: [fileURLToPath(new URL("../..", import.meta.url))] } },
  test: { environment: "jsdom", setupFiles: "./src/test-setup.ts", testTimeout: 20_000 },
});
