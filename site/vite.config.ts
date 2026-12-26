import { defineConfig, type Plugin } from "vite";

const SUMMARY_ID = "virtual:site-summary";
const RESOLVED_SUMMARY_ID = `\0${SUMMARY_ID}`;

type NodeBuiltin = {
  readFileSync: (path: URL | string, encoding: string) => string;
  fileURLToPath: (url: URL) => string;
};
const builtin = (name: string) =>
  (globalThis as unknown as { process: { getBuiltinModule: (m: string) => NodeBuiltin } }).process.getBuiltinModule(name);

/** Extracts only the rule count and myths from demo.json at build/dev time so the landing chunk doesn't bundle 61 KB of demo state. */
function siteSummary(): Plugin {
  const demoUrl = new URL("./src/app/demo.json", import.meta.url);
  const demoPath = builtin("node:url").fileURLToPath(demoUrl);
  const { readFileSync } = builtin("node:fs");
  return {
    name: "stratum-site-summary",
    resolveId(id) {
      if (id === SUMMARY_ID) return RESOLVED_SUMMARY_ID;
    },
    load(id) {
      if (id !== RESOLVED_SUMMARY_ID) return;
      this.addWatchFile(demoPath);
      const data = JSON.parse(readFileSync(demoUrl, "utf8")) as { look: { rows: unknown[]; myths: unknown[] } };
      return `export const ruleCount = ${data.look.rows.length};\nexport const myths = ${JSON.stringify(data.look.myths)};\n`;
    },
    handleHotUpdate({ file, server }) {
      if (file.replace(/\\/g, "/").endsWith("src/app/demo.json")) {
        const mod = server.moduleGraph.getModuleById(RESOLVED_SUMMARY_ID);
        if (mod) {
          server.moduleGraph.invalidateModule(mod);
          return [mod];
        }
      }
    },
  };
}

// `--mode app` builds the interface that goes inside stratum-gui: fixed names, raw binary WOFF2 fonts (no +33% base64 bloat).
export default defineConfig(({ mode }) => ({
  plugins: [siteSummary()],
  build:
    mode === "app"
      ? {
          target: "es2022",
          outDir: "dist-app",
          copyPublicDir: false,
          modulePreload: false,
          assetsInlineLimit: 0,
          rollupOptions: {
            input: "app.html",
            output: {
              entryFileNames: "app.js",
              assetFileNames: (info) => (info.names[0]?.endsWith(".css") ? "app.css" : "[name][extname]"),
              codeSplitting: false,
            },
          },
        }
      : { target: "es2022" },
}));
