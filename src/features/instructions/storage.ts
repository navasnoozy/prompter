import { z } from "../../shared/zod";
import {
  SETTINGS_KEYS,
  type SettingsDocument,
} from "../../shared/settingsGateway";
import {
  INSTRUCTION_COLORS,
  type InstructionLibrary,
  type InstructionPreset,
} from "./model";

const STORAGE_VERSION = 2;

const TextSchema = z.string().check(z.trim(), z.minLength(1));

const BaseInstructionSchema = z.object({
  id: TextSchema,
  name: TextSchema,
  color: z.enum(INSTRUCTION_COLORS),
});

const InstructionSchema = z.extend(BaseInstructionSchema, {
  beforeText: TextSchema,
  afterText: z._default(z.string().check(z.trim()), ""),
});

// Up to version 1, an instruction had a single text. It became the text that
// goes before the user's own.
const LegacyInstructionSchema = z.pipe(
  z.extend(BaseInstructionSchema, { instruction: TextSchema }),
  z.transform(({ instruction, ...base }) => ({
    ...base,
    beforeText: instruction,
    afterText: "",
  })),
);

const EntriesSchema = z.array(z.unknown());

const LibrarySchema = z.object({
  version: z.literal(STORAGE_VERSION),
  instructions: EntriesSchema,
});

// The first release stored the list itself, and version 1 used two names.
const LegacyLibrarySchema = z.union([
  z.pipe(
    EntriesSchema,
    z.transform((instructions) => ({ instructions })),
  ),
  z.object({ version: z.literal(1), instructions: EntriesSchema }),
  z.pipe(
    z.object({ version: z.literal(1), presets: EntriesSchema }),
    z.transform(({ presets }) => ({ instructions: presets })),
  ),
]);

type InstructionParser = (entry: unknown) => InstructionPreset | undefined;

function findStoredEntries(
  presets: unknown,
): { entries: unknown[]; parse: InstructionParser } | null {
  const current = LibrarySchema.safeParse(presets);
  if (current.success) {
    return {
      entries: current.data.instructions,
      parse: (entry) => InstructionSchema.safeParse(entry).data,
    };
  }

  const legacy = LegacyLibrarySchema.safeParse(presets);
  if (legacy.success) {
    return {
      entries: legacy.data.instructions,
      parse: (entry) => LegacyInstructionSchema.safeParse(entry).data,
    };
  }

  return null;
}

export type StoredInstructions = {
  instructions: InstructionPreset[];
  /**
   * Set when something stored is missing from `instructions`, because it could
   * not be read or repeats an ID. Then every save has to include this, or it
   * would delete the user's data.
   */
  unreadable: readonly unknown[];
};

/** Reads every format in which Prompter has ever stored instructions. */
export function decodeStoredInstructions(
  stored: Pick<SettingsDocument, "presets" | "unreadablePresets">,
): StoredInstructions {
  const { presets, unreadablePresets } = stored;
  if (presets === undefined || presets === null) {
    return { instructions: [], unreadable: [] };
  }

  const found = findStoredEntries(presets);
  const instructions = new Map<string, InstructionPreset>();
  for (const entry of found?.entries ?? []) {
    const instruction = found?.parse(entry);
    if (instruction && !instructions.has(instruction.id)) {
      instructions.set(instruction.id, instruction);
    }
  }

  const isComplete = found?.entries.length === instructions.size;
  // Kept even if someone changed it into something other than a list.
  const keptEarlier = [unreadablePresets ?? []].flat();
  return {
    instructions: [...instructions.values()],
    unreadable: isComplete ? [] : [...keptEarlier, presets],
  };
}

export function encodeLibrary(
  library: InstructionLibrary,
  unreadable: readonly unknown[],
): SettingsDocument {
  return {
    [SETTINGS_KEYS.presets]: {
      version: STORAGE_VERSION,
      instructions: library.instructions,
    },
    [SETTINGS_KEYS.selectedInstructionId]: library.selectedId,
    ...(unreadable.length > 0 && {
      [SETTINGS_KEYS.unreadablePresets]: unreadable,
    }),
  };
}
