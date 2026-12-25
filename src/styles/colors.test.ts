import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

// Read from disk, because Vitest replaces imported stylesheets by nothing.
const SOURCES = fileURLToPath(new URL("..", import.meta.url));
const read = (file: string) => readFileSync(join(SOURCES, file), "utf8");
const foundation = read("styles/foundation.css");
const stylesheets = readdirSync(SOURCES, { encoding: "utf8", recursive: true })
  .filter((file) => file.endsWith(".css"))
  .map(read);

/** The variables that `:root` has in one appearance. */
function variables(start: string): Map<string, string> {
  const from = foundation.indexOf(start);
  const block = foundation.slice(from, foundation.indexOf("}", from));
  return new Map(
    Array.from(
      block.matchAll(/(--[\w-]+):\s*([^;]+);/g),
      ([, name = "", value = ""]) => [name, value],
    ),
  );
}

const light = variables(":root {");
const dark = variables("@media (prefers-color-scheme: dark)");

/** The relative luminance and contrast ratio that WCAG 2.2 defines. */
function luminance(hex: string): number {
  return [0.2126, 0.7152, 0.0722].reduce((sum, weight, index) => {
    const start = 1 + index * 2;
    const channel = parseInt(hex.slice(start, start + 2), 16) / 255;
    const linear =
      channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
    return sum + weight * linear;
  }, 0);
}

function contrast(one: string, other: string): number {
  const ratio = (luminance(one) + 0.05) / (luminance(other) + 0.05);
  return Math.max(ratio, 1 / ratio);
}

const SURFACES = ["--page", "--paper", "--surface"];

/** Text needs 4.5:1. What shows a control or its state needs 3:1. */
const REQUIRED: [ratio: number, color: string, surfaces: string[]][] = [
  [4.5, "--text", SURFACES],
  [4.5, "--text-soft", SURFACES],
  [4.5, "--text-muted", SURFACES],
  [4.5, "--accent-text", SURFACES],
  [4.5, "--ok-text", SURFACES],
  [4.5, "--error-text", [...SURFACES, "--error-surface"]],
  [4.5, "--selected-text", ["--selected-surface"]],
  [3, "--accent", SURFACES],
  [3, "--border-strong", SURFACES],
  [3, "--selected-border", ["--paper"]],
];

describe("colours", () => {
  it("has a light and a dark value for each", () => {
    const colors = [...light.keys()].filter((name) =>
      /^(#|rgba?\()/.test(light.get(name) ?? ""),
    );
    expect(colors).toContain("--page");
    expect([...dark.keys()]).toEqual(colors);
  });

  it("defines every variable that a rule uses", () => {
    const used = stylesheets.flatMap((css) =>
      Array.from(css.matchAll(/var\((--[\w-]+)/g), ([, name = ""]) => name),
    );
    expect(used).toContain("--titlebar-height");
    expect(used.filter((name) => !light.has(name))).toEqual([]);
  });

  it.each([
    ["light", light],
    ["dark", dark],
  ])("can be read in %s", (_, values) => {
    const value = (name: string) => values.get(name) ?? "";
    for (const [ratio, color, surfaces] of REQUIRED) {
      for (const surface of surfaces) {
        expect(
          contrast(value(color), value(surface)),
          `${color} on ${surface}`,
        ).toBeGreaterThanOrEqual(ratio);
      }
    }
  });
});
