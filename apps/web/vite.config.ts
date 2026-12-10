import tailwindcss from "@tailwindcss/vite";
import { tanstackStart } from "@tanstack/react-start/plugin/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  // SPA mode: a static shell, so the same screens can later run inside Tauri.
  plugins: [tailwindcss(), tanstackStart({ spa: { enabled: true } }), react()],
  // apps/server (PORT, default 8080) serves /api.
  server: { proxy: { "/api": "http://localhost:8080" } },
});
