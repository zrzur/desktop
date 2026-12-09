// Lint rules for the page bridge (src/bridge) and the tests. The app
// itself is Rust (src-tauri): cargo clippy checks it.
import js from "@eslint/js";
import tseslint from "typescript-eslint";

export default tseslint.config(
  { ignores: ["src-tauri/**", "node_modules/**", "docs/**"] },
  js.configs.recommended,
  ...tseslint.configs.strict,
  {
    files: ["src/bridge/**/*.ts"],
    languageOptions: { parserOptions: { project: false } },
    rules: {
      "@typescript-eslint/no-unused-vars": ["error", { argsIgnorePattern: "^_", varsIgnorePattern: "^_" }],
      "no-console": ["error", { allow: ["warn", "error"] }],
    },
  },
  {
    files: ["test/**/*.mjs"],
    languageOptions: {
      globals: {
        process: "readonly",
        console: "readonly",
        URL: "readonly",
        Buffer: "readonly",
        setTimeout: "readonly",
        clearTimeout: "readonly",
        setInterval: "readonly",
        clearInterval: "readonly",
      },
    },
  },
);
