import { createDefaultInstructions } from "./defaults";
import type { InstructionLibrary, InstructionPreset } from "./model";

/**
 * A library always has an instruction, and one of them is selected. The ID may
 * come straight from the settings file, so it can be anything.
 */
export function createInstructionLibrary(
  instructions: InstructionPreset[],
  selectedId?: unknown,
): InstructionLibrary {
  const safeInstructions =
    instructions.length > 0 ? instructions : createDefaultInstructions();
  const selected =
    safeInstructions.find(({ id }) => id === selectedId) ??
    safeInstructions[0];

  return { instructions: safeInstructions, selectedId: selected.id };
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

  return {
    instructions: library.instructions.map((current) =>
      current.id === instruction.id ? instruction : current,
    ),
    selectedId: instruction.id,
  };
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
