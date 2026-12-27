import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import path from "node:path";

export default defineConfig(({ mode }) => ({
  plugins: [
    react(),
    tailwindcss(),
    // The online demo is the PC app, whole: a phone lays it out at the app's
    // opening window width (tauri.conf.json, width) and shrinks it to fit,
    // instead of squeezing the page beside the menu.
    mode === "demo" && {
      name: "demo-viewport",
      transformIndexHtml: (html: string) => html.replace("width=device-width, initial-scale=1.0", "width=1280"),
    },
  ],
  resolve: {
    alias: {
      "@": path.resolve(import.meta.dirname, "src"),
    },
  },
  // Tauri drives this dev server, so don't wipe its output, and don't let the
  // Rust build directory trigger frontend reloads.
  clearScreen: false,
  envPrefix: ["VITE_", "TAURI_ENV_"],
  server: {
    port: 5173,
    strictPort: true,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
  // Tauri will serve the built assets from a file:// style context later,
  // so keep asset paths relative rather than root-absolute. The online demo
  // is a website: a page opened at /candidates/4 must still find /assets.
  base: mode === "demo" ? "/" : "./",
  build: {
    outDir: "dist",
    emptyOutDir: true,
  },
}));
