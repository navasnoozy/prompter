import { decodeStoredInstructions } from "../features/instructions/storage";
import { initializeInstructionStore } from "../features/instructions/store";
import { useLifecycleStore } from "../features/lifecycle/store";
import { ProviderSchema } from "../features/providers/model";
import {
  decodeStoredNewChatMode,
  decodeStoredNewChatOverrides,
} from "../features/providers/newChat";
import { initializeProviderStore } from "../features/providers/store";
import { initializeSettingsStore } from "../features/settings/store";
import {
  settingsGateway,
  type SettingsDocument,
  type SettingsRecovery,
} from "../shared/settingsGateway";

function describeRecovery({ keptAs, restoredFrom }: SettingsRecovery): string {
  const outcome =
    restoredFrom === "backup"
      ? "Prompter restored the last backup"
      : "Prompter started with default settings";
  const files = keptAs.length === 1 ? "file" : "files";
  return `Your settings file was damaged. ${outcome} and kept the damaged ${files} as ${keptAs.join(" and ")}.`;
}

/**
 * Fills the stores before the first render: with the saved settings, and with
 * the state of the window, so that this render already opens the provider page.
 * Returns what the user should know about settings that could not be read.
 */
export async function bootstrapStores(): Promise<string[]> {
  const windowStatus = useLifecycleStore.getState().refreshStatus();
  const problems: string[] = [];
  let entries: SettingsDocument = {};
  try {
    const loaded = await settingsGateway.load();
    entries = loaded.entries;
    if (loaded.recovery) problems.push(describeRecovery(loaded.recovery));
  } catch {
    problems.push(
      "Prompter could not load saved settings. Defaults are being used for this session.",
    );
  }

  const instructions = decodeStoredInstructions(entries);
  if (instructions.unreadable.length > 0) {
    problems.push(
      "Prompter could not read all of your saved instructions. The unreadable ones stay in its settings file.",
    );
  }

  const newChat = decodeStoredNewChatOverrides(entries);
  if (newChat.unreadable.length > 0) {
    problems.push(
      "Prompter could not read all of your New chat settings and uses its built-in ones instead. The unreadable ones stay in its settings file.",
    );
  }

  initializeInstructionStore(instructions, entries.selectedInstructionId);
  initializeSettingsStore(entries.theme);
  initializeProviderStore(
    ProviderSchema.safeParse(entries.provider).data ?? "chatgpt",
    decodeStoredNewChatMode(entries.newChatMode),
    newChat.overrides,
    newChat.unreadable,
  );
  await windowStatus;
  return problems;
}
