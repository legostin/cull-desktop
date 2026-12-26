import { defineConfig } from "vite";
export default defineConfig({
  server: { port: 5179, strictPort: true, fs: { allow: [".."] } },
  build: { target: "safari16", outDir: "dist", emptyOutDir: true },
});
