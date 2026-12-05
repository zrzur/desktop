/**
 * Builds the page bridge (src/bridge/index.ts) into one script with no
 * imports, src-tauri/gen/bridge.js, which the app runs in the page before
 * the page's own scripts (src-tauri/src/bridge.rs). Not minified: what runs
 * in the page stays readable for review.
 */
import { fileURLToPath } from "node:url";

import { defineConfig } from "vite";

export default defineConfig({
  publicDir: false,
  build: {
    outDir: fileURLToPath(new URL("./src-tauri/gen", import.meta.url)),
    emptyOutDir: false,
    target: ["chrome120", "safari15.4"],
    minify: false,
    sourcemap: false,
    reportCompressedSize: false,
    lib: {
      entry: fileURLToPath(new URL("./src/bridge/index.ts", import.meta.url)),
      formats: ["iife"],
      name: "zrzurBridge",
      fileName: () => "bridge.js",
    },
  },
});
