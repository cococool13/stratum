import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  build: { target: "es2022" },
  // The rules live with the app, so the site can't fall behind it.
  server: { fs: { allow: [".."] } },
});
