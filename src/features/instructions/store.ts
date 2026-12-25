import { create } from "zustand";
import { createId } from "../../shared/ids";
import {
  publishNotice,
  publishNoticeIfCurrent,
} from "../../shared/notices";
import { settingsGateway, SETTINGS_KEYS } from "../../shared/settingsGateway";
import {
  addInstruction,
  createInstructionLibrary,
  getSelectedInstruction,
  removeInstruction,
  selectInstruction,
  updateInstruction,
} from "./collection";
import { createDefaultInstructions } from "./defaults";
import type {
  InstructionDraft,
  InstructionLibrary,
  InstructionPreset,
} from "./model";
import { normalizeInstructionDraft } from "./model";
import { encodeLibrary, type StoredInstructions } from "./storage";

type InstructionState = {
  library: InstructionLibrary;
  /** Stored data that every save has to keep, see `StoredInstructions`. */
  unreadable: StoredInstructions["unreadable"];
  select: (id: string) => void;
  /** Says why and returns `false` if the draft cannot be an instruction. */
  saveDraft: (draft: InstructionDraft) => boolean;
  deleteInstruction: (id: string) => void;
};

let persistenceSequence = 0;

function persistLibrary(
  { library, unreadable }: InstructionState,
  successMessage: string,
): void {
  const sequence = ++persistenceSequence;
  const progressNoticeId = publishNotice(
    "progress",
    "Saving instruction library…",
  );
  void settingsGateway
    .writeMany(encodeLibrary(library, unreadable))
    .then((saved) => {
      if (saved && sequence === persistenceSequence) {
        publishNoticeIfCurrent(progressNoticeId, "success", successMessage);
      }
    });
}

export const useInstructionStore = create<InstructionState>()((set, get) => ({
  library: createInstructionLibrary(createDefaultInstructions()),
  unreadable: [],

  select: (id) => {
    set((state) => ({ library: selectInstruction(state.library, id) }));
    void settingsGateway.write(
      SETTINGS_KEYS.selectedInstructionId,
      get().library.selectedId,
    );
  },

  saveDraft: (draft) => {
    const normalized = normalizeInstructionDraft(draft);
    if (!normalized.name || !normalized.beforeText) {
      publishNotice(
        "error",
        "An instruction needs both a name and before-text instruction.",
      );
      return false;
    }

    const instruction: InstructionPreset = {
      ...normalized,
      id: normalized.id ?? createId(),
    };
    set((state) => ({
      library: normalized.id
        ? updateInstruction(state.library, instruction)
        : addInstruction(state.library, instruction),
    }));
    persistLibrary(get(), "Instruction saved");
    return true;
  },

  deleteInstruction: (id) => {
    set((state) => ({ library: removeInstruction(state.library, id) }));
    persistLibrary(get(), "Instruction deleted");
  },
}));

export function selectedInstructionOf(state: {
  library: InstructionLibrary;
}): InstructionPreset {
  return getSelectedInstruction(state.library);
}

export function initializeInstructionStore(
  { instructions, unreadable }: StoredInstructions,
  selectedId: unknown,
): void {
  useInstructionStore.setState({
    library: createInstructionLibrary(instructions, selectedId),
    unreadable,
  });
}
