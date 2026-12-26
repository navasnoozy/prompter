import { readdirSync } from "node:fs";
import js from "@eslint/js";
import reactHooks from "eslint-plugin-react-hooks";
import { defineConfig } from "eslint/config";
import globals from "globals";
import tseslint from "typescript-eslint";

const SHARED_ZOD = {
  regex: "^zod(/|$)",
  message: "Import z from shared/zod, which has the smaller form of it.",
};

// From disk, so that a new feature stands alone until it is listed below.
const FEATURES = readdirSync(new URL("src/features", import.meta.url), {
  withFileTypes: true,
})
  .filter((entry) => entry.isDirectory())
  .map((entry) => entry.name);

/** Which other features a feature may import. The rest stand alone. */
const MAY_IMPORT = {
  providers: ["instructions", "lifecycle", "quickCapture"],
  settings: ["instructions", "lifecycle", "quickCapture", "providers"],
};

/**
 * Modules depend in one direction. `app` puts the features together and may
 * import everything, `shared` knows neither `app` nor a feature.
 */
function layer(folder, features) {
  const forbidden = ["app", ...FEATURES].filter(
    (name) => !features.includes(name) && !folder.endsWith(`/${name}`),
  );
  return {
    files: [`src/${folder}/**/*.{ts,tsx}`],
    rules: {
      // Replaces the options of the general rule, so it repeats them.
      "no-restricted-imports": [
        "error",
        {
          patterns: [
            SHARED_ZOD,
            {
              regex: `\\.\\./(.*/)?(${forbidden.join("|")})/`,
              message: `src/${folder} must not depend on it. See "Architecture" in README.md.`,
            },
          ],
        },
      ],
    },
  };
}

export default defineConfig(
  { ignores: ["dist", "src-tauri/target", "src-tauri/gen", "node_modules"] },
  {
    // These rules know the types, so they also find a forgotten promise.
    files: ["**/*.{ts,tsx}"],
    extends: [js.configs.recommended, tseslint.configs.recommendedTypeChecked],
    languageOptions: {
      parserOptions: { projectService: true },
    },
  },
  {
    files: ["src/**/*.{ts,tsx}"],
    plugins: { "react-hooks": reactHooks },
    rules: {
      ...reactHooks.configs.recommended.rules,
      "no-restricted-imports": ["error", { patterns: [SHARED_ZOD] }],
      "no-restricted-syntax": [
        "error",
        {
          selector: "ImportExpression, TSImportType",
          message: "Use an import statement. The layer rules see nothing else.",
        },
      ],
    },
    languageOptions: {
      globals: globals.browser,
    },
  },
  layer("shared", []),
  ...FEATURES.map((name) => layer(`features/${name}`, MAY_IMPORT[name] ?? [])),
  {
    files: ["src/shared/zod.ts"],
    rules: { "no-restricted-imports": "off" },
  },
  {
    files: ["src/**/*.test.{ts,tsx}"],
    rules: {
      // `expect(gateway.show)` only looks at the mock and never calls it.
      "@typescript-eslint/unbound-method": "off",
      // Loads a module again, or names the type of the one a mock replaces.
      "no-restricted-syntax": "off",
    },
  },
  {
    // The provider fill script runs inside the provider page, not the app
    // bundle, but should still be linted as browser JavaScript.
    files: ["src-tauri/src/provider/*.js"],
    extends: [js.configs.recommended],
    languageOptions: {
      globals: globals.browser,
    },
  },
  {
    files: ["*.config.js"],
    extends: [js.configs.recommended],
    languageOptions: {
      globals: globals.node,
    },
  },
);
