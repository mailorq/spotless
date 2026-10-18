// SPDX-License-Identifier: GPL-3.0-or-later
import js from "@eslint/js";
import reactHooks from "eslint-plugin-react-hooks";
import globals from "globals";
import tseslint from "typescript-eslint";

const TEST_CONTROL = "/^(skip|only|todo|skipIf|runIf|fails)$/";

export default tseslint.config(
  { ignores: ["dist", "src-tauri", "crates", "target", "node_modules"] },
  { linterOptions: { noInlineConfig: true } },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  {
    files: ["src/**/*.{ts,tsx}"],
    languageOptions: { globals: globals.browser },
    plugins: { "react-hooks": reactHooks },
    rules: reactHooks.configs.recommended.rules,
  },
  {
    files: ["scripts/**/*.mjs", "*.config.{js,ts}"],
    languageOptions: { globals: globals.node },
  },
  {
    files: ["**/*.{test,spec}.{js,jsx,mjs,cjs,ts,tsx,mts,cts}"],
    rules: {
      "no-restricted-syntax": [
        "error",
        {
          selector: `MemberExpression[computed=false][property.name=${TEST_CONTROL}]`,
          message: "Skipped, focused, conditional and todo tests are not allowed",
        },
        {
          selector: `MemberExpression[computed=true][property.value=${TEST_CONTROL}]`,
          message: "Skipped, focused, conditional and todo tests are not allowed",
        },
      ],
    },
  },
);
