import { DEFAULT_INSTRUCTIONS } from "./defaults";
import type { InstructionLibrary, InstructionPreset } from "./model";

/**
 * An empty list becomes the built-in instructions. The ID may come straight
 * from the settings file, so it can be anything.
 */
export function createInstructionLibrary(
  stored: readonly InstructionPreset[],
  selectedId?: unknown,
): InstructionLibrary {
  const [first, ...others] = stored;
  const instructions: InstructionLibrary["instructions"] = first
    ? [first, ...others]
    : DEFAULT_INSTRUCTIONS;
  const selected =
    instructions.find(({ id }) => id === selectedId) ?? instructions[0];

  return { instructions, selectedId: selected.id };
}

export function selectInstruction(
  library: InstructionLibrary,
  id: string,
): InstructionLibrary {
  if (!library.instructions.some((instruction) => instruction.id === id)) {
    return library;
  }
  return { ...library, selectedId: id };
}

export function addInstruction(
  library: InstructionLibrary,
  instruction: InstructionPreset,
): InstructionLibrary {
  return {
    instructions: [...library.instructions, instruction],
    selectedId: instruction.id,
  };
}

export function updateInstruction(
  library: InstructionLibrary,
  instruction: InstructionPreset,
): InstructionLibrary {
  if (!library.instructions.some((current) => current.id === instruction.id)) {
    return library;
  }

  return createInstructionLibrary(
    library.instructions.map((current) =>
      current.id === instruction.id ? instruction : current,
    ),
    instruction.id,
  );
}

export function removeInstruction(
  library: InstructionLibrary,
  id: string,
): InstructionLibrary {
  if (library.instructions.length <= 1) return library;

  const instructions = library.instructions.filter(
    (instruction) => instruction.id !== id,
  );
  if (instructions.length === library.instructions.length) return library;

  return createInstructionLibrary(instructions, library.selectedId);
}

export function getSelectedInstruction(
  library: InstructionLibrary,
): InstructionPreset {
  return (
    library.instructions.find(
      (instruction) => instruction.id === library.selectedId,
    ) ?? library.instructions[0]
  );
}
