import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// `--mode app` builds the interface that goes inside stratum-gui: three files with fixed names.
export default defineConfig(({ mode }) => ({
  plugins: [react()],
  build:
    mode === "app"
      ? {
          target: "es2022",
          outDir: "dist-app",
          copyPublicDir: false,
          modulePreload: false,
          assetsInlineLimit: 1e6,
          rollupOptions: {
            input: "app.html",
            output: { entryFileNames: "app.js", assetFileNames: "app[extname]", codeSplitting: false },
          },
        }
      : { target: "es2022" },
}));
