import { defineConfig } from "vite";
import solid from "@solidjs/vite-plugin";

const backend = "http://127.0.0.1:3000";

export default defineConfig({
  plugins: [solid()],
  server: {
    port: 5173,
    proxy: {
      "/api": backend,
      "/auth": backend,
      "/images": backend,
    },
  },
  build: { target: "es2022" },
});
