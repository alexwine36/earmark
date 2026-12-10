import tailwindcss from "@tailwindcss/vite";
import { tanstackStart } from "@tanstack/react-start/plugin/vite";
import react from "@vitejs/plugin-react";
import { defineConfig, loadEnv } from "vite";

export default defineConfig(({ mode }) => ({
  // SPA mode: a static shell, so the same screens can later run inside Tauri.
  plugins: [tailwindcss(), tanstackStart({ spa: { enabled: true } }), react()],
  // apps/server serves /api: API_URL, or the server's default port.
  server: {
    proxy: {
      "/api": loadEnv(mode, ".", "API_").API_URL ?? "http://localhost:8080",
    },
  },
}));
