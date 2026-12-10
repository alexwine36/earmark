import tailwindcss from "@tailwindcss/vite";
import { tanstackStart } from "@tanstack/react-start/plugin/vite";
import react from "@vitejs/plugin-react";
import { defineConfig, loadEnv } from "vite";

export default defineConfig(({ mode }) => {
  // The root .env, which the server reads too; variables set in the shell win.
  const env = loadEnv(mode, "../..", ["API_", "PORT"]);
  return {
    // SPA mode: a static shell, so the same screens can later run inside Tauri.
    plugins: [
      tailwindcss(),
      tanstackStart({ spa: { enabled: true } }),
      react(),
    ],
    // apps/server serves /api: API_URL, or the server on its PORT.
    // The SPA shell is prerendered through a preview server; in Docker "localhost" listens
    // and connects on different address families, so pin IPv4.
    preview: { host: "127.0.0.1" },
    server: {
      proxy: {
        "/api": env.API_URL || `http://localhost:${env.PORT || 8080}`,
      },
    },
  };
});
