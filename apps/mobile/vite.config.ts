import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// The simulator reaches the dev server on this Mac; a device needs TAURI_DEV_HOST (set by `tauri ios dev`).
const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  plugins: [tailwindcss(), react()],
  clearScreen: false,
  server: { port: 3001, strictPort: true, host: host || false },
});
