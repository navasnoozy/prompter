import js from "@eslint/js";
import reactHooks from "eslint-plugin-react-hooks";
import globals from "globals";
import tseslint from "typescript-eslint";

const CONFIGURED_ZOD = {
  name: "zod",
  message: "Import z from shared/zod, which configures it.",
};

/** Which other features a feature may import. */
const FEATURES = {
  instructions: [],
  lifecycle: [],
  quickCapture: [],
  providers: ["instructions", "lifecycle", "quickCapture"],
  settings: ["instructions", "lifecycle", "quickCapture", "providers"],
};

/**
 * Modules depend in one direction. `app` puts the features together and may
 * import everything, `shared` knows neither `app` nor a feature.
 */
function layer(folder, features) {
  const forbidden = ["app", ...Object.keys(FEATURES)].filter(
    (name) => !features.includes(name) && !folder.endsWith(`/${name}`),
  );
  return {
    files: [`src/${folder}/**/*.{ts,tsx}`],
    rules: {
      // Replaces the options of the general rule, so it repeats them.
      "no-restricted-imports": [
        "error",
        {
          paths: [CONFIGURED_ZOD],
          patterns: [
            {
              regex: `^\\.\\..*/(${forbidden.join("|")})/`,
              message: `src/${folder} must not depend on it. See "Architecture" in README.md.`,
            },
          ],
        },
      ],
    },
  };
}

export default tseslint.config(
  { ignores: ["dist", "src-tauri/target", "src-tauri/gen", "node_modules"] },
  {
    files: ["src/**/*.{ts,tsx}"],
    extends: [js.configs.recommended, ...tseslint.configs.recommended],
    plugins: { "react-hooks": reactHooks },
    rules: {
      ...reactHooks.configs.recommended.rules,
      "no-restricted-imports": ["error", { paths: [CONFIGURED_ZOD] }],
    },
    languageOptions: {
      globals: globals.browser,
    },
  },
  layer("shared", []),
  ...Object.entries(FEATURES).map(([name, features]) =>
    layer(`features/${name}`, features),
  ),
  {
    files: ["src/shared/zod.ts"],
    rules: { "no-restricted-imports": "off" },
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
    files: ["*.config.js", "*.config.ts", "vite.config.ts"],
    extends: [js.configs.recommended, ...tseslint.configs.recommended],
    languageOptions: {
      globals: globals.node,
    },
  },
);
