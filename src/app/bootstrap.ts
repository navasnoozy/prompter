import { decodeStoredInstructions } from "../features/instructions/storage";
import { initializeInstructionStore } from "../features/instructions/store";
import { ProviderSchema } from "../features/providers/model";
import {
  decodeStoredNewChatMode,
  decodeStoredNewChatOverrides,
} from "../features/providers/newChat";
import { initializeProviderStore } from "../features/providers/store";
import {
  initializeSettingsStore,
  type AppTheme,
} from "../features/settings/store";
import { publishNotice } from "../shared/notices";
import {
  settingsGateway,
  type SettingsDocument,
  type SettingsRecovery,
} from "../shared/settingsGateway";

function systemTheme(): AppTheme {
  return typeof window !== "undefined" &&
    window.matchMedia?.("(prefers-color-scheme: dark)").matches
    ? "dark"
    : "light";
}

function describeRecovery({ keptAs, restoredFrom }: SettingsRecovery): string {
  const outcome =
    restoredFrom === "backup"
      ? "Prompter restored the last backup"
      : "Prompter started with default settings";
  const files = keptAs.length === 1 ? "file" : "files";
  return `Your settings file was damaged. ${outcome} and kept the damaged ${files} as ${keptAs.join(" and ")}.`;
}

/** Fills the stores with the saved settings, before the first render. */
export async function bootstrapStores(): Promise<void> {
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

  initializeInstructionStore(instructions, entries.selectedInstructionId);
  initializeSettingsStore(
    entries.theme === "light" || entries.theme === "dark"
      ? entries.theme
      : systemTheme(),
  );
  initializeProviderStore(
    ProviderSchema.safeParse(entries.provider).data ?? "chatgpt",
    decodeStoredNewChatMode(entries.newChatMode),
    decodeStoredNewChatOverrides(entries.newChatOverrides),
  );
  if (problems.length > 0) publishNotice("error", problems.join(" "));
}
