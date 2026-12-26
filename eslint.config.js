// SPDX-License-Identifier: GPL-3.0-or-later
import js from "@eslint/js";
import reactHooks from "eslint-plugin-react-hooks";
import globals from "globals";
import tseslint from "typescript-eslint";

const TEST_CONTROL = "/^(skip|only|todo|skipIf|runIf|fails)$/";
const HTML_SINK_NAMES = "/^(innerHTML|outerHTML|insertAdjacentHTML|srcdoc|createContextualFragment|setHTMLUnsafe)$/";

// Titles and other metadata come from untrusted sources and are rendered only as text.
const HTML_SINKS = [
  {
    selector: "JSXAttribute[name.name=/^(dangerouslySetInnerHTML|srcDoc)$/]",
    message: "Rendering HTML strings is not allowed",
  },
  {
    selector: `MemberExpression[computed=false][property.name=${HTML_SINK_NAMES}]`,
    message: "Writing HTML strings is not allowed",
  },
  {
    selector: `MemberExpression[computed=true][property.value=${HTML_SINK_NAMES}]`,
    message: "Writing HTML strings is not allowed",
  },
  {
    selector: `Property[key.name=${HTML_SINK_NAMES}], Property[key.value=${HTML_SINK_NAMES}]`,
    message: "Writing HTML strings is not allowed",
  },
  {
    selector: "MemberExpression[object.name='document'][property.name=/^(write|writeln)$/]",
    message: "Writing HTML strings is not allowed",
  },
];

export default tseslint.config(
  { ignores: ["dist", "src-tauri", "crates", "target", "node_modules"] },
  { linterOptions: { noInlineConfig: true } },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  {
    files: ["src/**/*.{ts,tsx}"],
    languageOptions: { globals: globals.browser },
    plugins: { "react-hooks": reactHooks },
    rules: {
      ...reactHooks.configs.recommended.rules,
      "no-restricted-syntax": ["error", ...HTML_SINKS],
      "no-eval": "error",
      "no-implied-eval": "error",
      "no-new-func": "error",
    },
  },
  {
    // TanStack Virtual returns functions that React Compiler cannot memoize. The project is not
    // built with the compiler, and these modules, the only callers of `useVirtualizer`, opt out of it.
    files: ["src/ui/useVirtualRows.ts", "src/features/library/useWall.ts"],
    rules: { "react-hooks/incompatible-library": "off" },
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
