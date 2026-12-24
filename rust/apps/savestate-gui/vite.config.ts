import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

// The page lives in ui/. It reads two folders of the 3.x app directly, so
// there is one copy of each: lang/*.json (translations) and icons/*.svg.
const repoRoot = fileURLToPath(new URL("../../..", import.meta.url));
const ui = fileURLToPath(new URL("./ui", import.meta.url));

export default defineConfig({
  root: ui,
  plugins: [react()],
  clearScreen: false,
  resolve: {
    alias: {
      "@lang": `${repoRoot}/lang`,
      "@icons": `${repoRoot}/icons`,
    },
  },
  server: {
    port: 1421,
    strictPort: true,
    // lang/ and icons/ are outside ui/.
    fs: { allow: [repoRoot] },
  },
  build: {
    outDir: fileURLToPath(new URL("./dist", import.meta.url)),
    emptyOutDir: true,
    target: "es2022",
    rollupOptions: {
      input: {
        main: `${ui}/index.html`,
        toast: `${ui}/toast.html`,
      },
    },
  },
  test: {
    root: ui,
    include: ["src/**/*.test.ts"],
    environment: "node",
    // themeColors.test.ts reads the variables of themes.css.
    css: { include: [/\.css\?raw/] },
  },
});
