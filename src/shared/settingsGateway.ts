import { invoke } from "@tauri-apps/api/core";
import { publishNotice } from "./notices";
import { z } from "./zod";

/** `save_settings` refuses the whole update if it contains any other key. */
export const SETTINGS_KEYS = {
  presets: "presets",
  unreadablePresets: "unreadablePresets",
  selectedInstructionId: "selectedInstructionId",
  theme: "theme",
  provider: "provider",
  newChatMode: "newChatMode",
  newChatOverrides: "newChatOverrides",
  unreadableNewChatOverrides: "unreadableNewChatOverrides",
} as const;

export type SettingsKey = (typeof SETTINGS_KEYS)[keyof typeof SETTINGS_KEYS];
export type SettingsDocument = Partial<Record<SettingsKey, unknown>>;

export const RestoredFromSchema = z.enum(["backup", "defaults"]);

/** What the native side did because the settings file was damaged. */
const SettingsRecoverySchema = z.strictObject({
  /** The names the damaged files have now. */
  keptAs: z.array(z.string().check(z.minLength(1))).check(z.minLength(1)),
  restoredFrom: RestoredFromSchema,
});

export type SettingsRecovery = z.infer<typeof SettingsRecoverySchema>;

export const SettingsLoadResponseSchema = z.strictObject({
  version: z.literal(2),
  sessionId: z.int().check(z.positive()),
  entries: z.record(z.string(), z.unknown()),
  recovery: z.nullable(SettingsRecoverySchema),
});

export type LoadedSettings = {
  entries: SettingsDocument;
  recovery: SettingsRecovery | null;
};

export const SETTINGS_COMMANDS = {
  load: "load_settings",
  save: "save_settings",
} as const;

let activeSessionId: number | null = null;
let nextRevision = 0;

function parseLoadResponse(value: unknown): LoadedSettings {
  const result = SettingsLoadResponseSchema.safeParse(value);
  if (!result.success) {
    throw new Error("The native settings response was invalid.");
  }

  const entries: SettingsDocument = {};
  for (const key of Object.values(SETTINGS_KEYS)) {
    if (Object.prototype.hasOwnProperty.call(result.data.entries, key)) {
      entries[key] = result.data.entries[key];
    }
  }
  activeSessionId = result.data.sessionId;
  nextRevision = 0;
  return { entries, recovery: result.data.recovery };
}

async function dispatchWrite(entries: SettingsDocument): Promise<boolean> {
  if (activeSessionId === null) {
    publishNotice(
      "error",
      "Prompter could not save your settings because the settings session is unavailable.",
    );
    return false;
  }

  const revision = ++nextRevision;
  try {
    // Dispatch immediately. The native layer applies per-key revisions under
    // one mutex, so out-of-order command completion cannot restore stale data.
    await invoke(SETTINGS_COMMANDS.save, {
      entries,
      sessionId: activeSessionId,
      revision,
    });
    return true;
  } catch {
    publishNotice(
      "error",
      "Prompter could not save your settings. Changes may be lost when it closes.",
    );
    return false;
  }
}

export const settingsGateway = {
  async load(): Promise<LoadedSettings> {
    activeSessionId = null;
    return parseLoadResponse(await invoke<unknown>(SETTINGS_COMMANDS.load));
  },

  write(key: SettingsKey, value: unknown): Promise<boolean> {
    return dispatchWrite({ [key]: value });
  },

  writeMany(entries: SettingsDocument): Promise<boolean> {
    return dispatchWrite(entries);
  },
};
