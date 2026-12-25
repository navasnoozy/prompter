export const INSTRUCTION_COLORS = [
  "violet",
  "blue",
  "amber",
  "green",
  "rose",
] as const;

export type InstructionColor = (typeof INSTRUCTION_COLORS)[number];

export type InstructionPreset = {
  id: string;
  name: string;
  beforeText: string;
  afterText: string;
  color: InstructionColor;
};

export type InstructionDraft = Omit<InstructionPreset, "id"> & {
  id?: string;
};

/** A library always has an instruction, and one of them is selected. */
export type InstructionLibrary = {
  instructions: readonly [InstructionPreset, ...InstructionPreset[]];
  selectedId: string;
};

export function normalizeInstructionDraft(
  draft: InstructionDraft,
): InstructionDraft {
  return {
    ...draft,
    id: draft.id?.trim() || undefined,
    name: draft.name.trim(),
    beforeText: draft.beforeText.trim(),
    afterText: draft.afterText.trim(),
  };
}
