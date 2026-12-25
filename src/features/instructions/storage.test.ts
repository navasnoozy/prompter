import { describe, expect, it } from "vitest";
import type { InstructionLibrary } from "./model";
import { decodeStoredInstructions, encodeLibrary } from "./storage";

function readable(presets: unknown) {
  return decodeStoredInstructions({ presets }).instructions;
}

const legacyInstruction = {
  id: "friendly",
  name: " Friendly email ",
  instruction: " Rewrite this warmly. ",
  color: "rose",
};

const versionTwoInstruction = {
  id: "concise",
  name: " Concise ",
  beforeText: " Make this shorter. ",
  afterText: " Return only the result. ",
  color: "green",
};

describe("instruction storage decoder", () => {
  it("migrates the original raw-array format into before and after fields", () => {
    expect(readable([legacyInstruction])).toEqual([
      {
        id: "friendly",
        name: "Friendly email",
        beforeText: "Rewrite this warmly.",
        afterText: "",
        color: "rose",
      },
    ]);
  });

  it("migrates version-one objects without losing custom instructions", () => {
    expect(
      readable({
        version: 1,
        instructions: [legacyInstruction],
      }),
    ).toEqual([
      {
        id: "friendly",
        name: "Friendly email",
        beforeText: "Rewrite this warmly.",
        afterText: "",
        color: "rose",
      },
    ]);
  });

  it("reads version two, trims fields, and accepts an empty after instruction", () => {
    expect(
      readable({
        version: 2,
        instructions: [
          versionTwoInstruction,
          {
            ...versionTwoInstruction,
            id: "no-after",
            name: "No after",
            afterText: "   ",
          },
        ],
      }),
    ).toEqual([
      {
        id: "concise",
        name: "Concise",
        beforeText: "Make this shorter.",
        afterText: "Return only the result.",
        color: "green",
      },
      {
        id: "no-after",
        name: "No after",
        beforeText: "Make this shorter.",
        afterText: "",
        color: "green",
      },
    ]);
  });

  it("drops malformed version-two entries and duplicate identifiers", () => {
    expect(
      readable({
        version: 2,
        instructions: [
          versionTwoInstruction,
          { ...versionTwoInstruction, name: "Duplicate" },
          { ...versionTwoInstruction, id: "empty-before", beforeText: " " },
          { ...versionTwoInstruction, id: "bad-after", afterText: 42 },
          { ...versionTwoInstruction, id: "bad-color", color: "red" },
          null,
        ],
      }),
    ).toHaveLength(1);
  });

  it("rejects unknown storage versions and invalid roots", () => {
    expect(
      readable({ version: 3, instructions: [versionTwoInstruction] }),
    ).toEqual([]);
    expect(readable("invalid")).toEqual([]);
    expect(readable(null)).toEqual([]);
  });

  it.each([
    ["nothing", undefined],
    ["the first format", [legacyInstruction]],
    ["version one", { version: 1, presets: [legacyInstruction] }],
    ["version two", { version: 2, instructions: [versionTwoInstruction] }],
    ["an empty list", { version: 2, instructions: [] }],
  ])("has nothing to keep after reading %s", (_name, presets) => {
    expect(
      decodeStoredInstructions({ presets, unreadablePresets: ["earlier"] })
        .unreadable,
    ).toEqual([]);
  });

  it.each([
    ["a newer version", { version: 3, instructions: [versionTwoInstruction] }],
    ["something else", "invalid"],
    [
      "an unknown color",
      {
        version: 2,
        instructions: [
          versionTwoInstruction,
          { ...versionTwoInstruction, id: "other", color: "red" },
        ],
      },
    ],
    [
      "a repeated ID",
      {
        version: 2,
        instructions: [
          versionTwoInstruction,
          { ...versionTwoInstruction, beforeText: "Different" },
        ],
      },
    ],
    ["one bad entry in the first format", [legacyInstruction, { id: "x" }]],
  ])("keeps the original when it contains %s", (_name, presets) => {
    expect(decodeStoredInstructions({ presets }).unreadable).toEqual([presets]);
    expect(
      decodeStoredInstructions({ presets, unreadablePresets: ["earlier"] })
        .unreadable,
    ).toEqual(["earlier", presets]);
    expect(
      decodeStoredInstructions({ presets, unreadablePresets: { edited: true } })
        .unreadable,
    ).toEqual([{ edited: true }, presets]);
  });

  it("reads back exactly what it stored", () => {
    const library: InstructionLibrary = {
      instructions: [
        {
          id: "one",
          name: "Übersetzen 🇯🇵",
          beforeText: 'Line one\nLine "two"\t\u2028end',
          afterText: "",
          color: "violet",
        },
        {
          id: "two",
          name: "Two",
          beforeText: "Before",
          afterText: "After",
          color: "rose",
        },
      ],
      selectedId: "two",
    };

    const stored = JSON.parse(
      JSON.stringify(encodeLibrary(library, [])),
    ) as Record<string, unknown>;

    expect(decodeStoredInstructions(stored)).toEqual({
      instructions: library.instructions,
      unreadable: [],
    });
    expect(stored.selectedInstructionId).toBe("two");
    expect(stored).not.toHaveProperty("unreadablePresets");
  });
});
