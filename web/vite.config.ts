import { defineConfig } from "vitest/config";

export default defineConfig({
  build: {
    outDir: "dist",
    emptyOutDir: true,
    assetsInlineLimit: 0,
    target: "es2022",
  },
  server: {
    proxy: {
      "/api": "http://127.0.0.1:47821",
      "/auth": "http://127.0.0.1:47821",
    },
  },
  test: {
    environment: "node",
  },
});
