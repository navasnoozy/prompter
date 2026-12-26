// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from "vitest";
import contract from "../../contracts/ipc.json";
import { useInstructionStore } from "../features/instructions/store";
import { useLifecycleStore } from "../features/lifecycle/store";
import { useProviderStore } from "../features/providers/store";
import { useSettingsStore } from "../features/settings/store";
import { bootstrapStores } from "./bootstrap";

type NativeSettings = {
  entries: Record<string, unknown>;
  recovery: unknown;
  failLoad: boolean;
};

const native = vi.hoisted(
  (): NativeSettings => ({ entries: {}, recovery: null, failLoad: false }),
);

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(
    (command: string): Promise<unknown> => {
      if (command === "load_settings") {
        return native.failLoad
          ? Promise.reject(new Error("load failed"))
          : Promise.resolve({
              version: 2,
              sessionId: 11,
              entries: native.entries,
              recovery: native.recovery,
            });
      }
      if (command === "get_app_lifecycle_status") {
        return Promise.resolve(contract.replies.appLifecycleStatus);
      }
      return Promise.reject(new Error(`Unexpected command: ${command}`));
    },
  ),
}));

const CUSTOM_PRESETS = {
  version: 2,
  instructions: [
    {
      id: "custom",
      name: "Custom",
      beforeText: "Rewrite warmly",
      afterText: "",
      color: "rose",
    },
    {
      id: "second",
      name: "Second",
      beforeText: "Rewrite briefly",
      afterText: "",
      color: "blue",
    },
  ],
};

async function boot() {
  const problems = await bootstrapStores();
  return {
    problems,
    library: useInstructionStore.getState().library,
    theme: useSettingsStore.getState().theme,
    provider: useProviderStore.getState().provider,
  };
}

describe("bootstrap", () => {
  beforeEach(() => {
    native.entries = {};
    native.recovery = null;
    native.failLoad = false;
  });

  it("falls back to defaults when nothing is persisted", async () => {
    const { library, provider, theme, problems } = await boot();

    expect(library.instructions[0].id).toBe("clearer");
    expect(library.selectedId).toBe("clearer");
    expect(provider).toBe("chatgpt");
    expect(theme).toBe("system");
    expect(problems).toEqual([]);
    expect(useLifecycleStore.getState().status).toEqual(
      contract.replies.appLifecycleStatus,
    );
  });

  it("loads durable settings when present", async () => {
    native.entries = {
      presets: CUSTOM_PRESETS,
      selectedInstructionId: "second",
      theme: "dark",
      provider: "gemini",
    };

    const { library, provider, theme, problems } = await boot();

    expect(library.instructions).toEqual(CUSTOM_PRESETS.instructions);
    expect(library.selectedId).toBe("second");
    expect(theme).toBe("dark");
    expect(provider).toBe("gemini");
    expect(problems).toEqual([]);
  });

  it("surfaces durable load failures gracefully", async () => {
    native.failLoad = true;

    const { library, provider, problems } = await boot();

    expect(library.instructions[0].id).toBe("clearer");
    expect(provider).toBe("chatgpt");
    expect(problems).toEqual([
      expect.stringContaining("could not load saved settings"),
    ]);
  });

  it.each(["nonexistent-id", 42, null])(
    "ignores the selected instruction ID %s, which matches no instruction",
    async (selectedInstructionId) => {
      native.entries = { presets: CUSTOM_PRESETS, selectedInstructionId };

      const { library } = await boot();

      expect(library.instructions).toEqual(CUSTOM_PRESETS.instructions);
      expect(library.selectedId).toBe("custom");
    },
  );

  it("falls back to chatgpt when an invalid provider is persisted", async () => {
    native.entries = { provider: "invalid-provider" };

    expect((await boot()).provider).toBe("chatgpt");
  });

  it("says what happened to a damaged settings file", async () => {
    native.recovery = {
      keptAs: ["settings.damaged-1.json"],
      restoredFrom: "backup",
    };
    expect((await boot()).problems).toEqual([
      "Your settings file was damaged. Prompter restored the last backup and kept the damaged file as settings.damaged-1.json.",
    ]);

    native.recovery = {
      keptAs: ["settings.damaged-1.json", "settings.damaged-2.json"],
      restoredFrom: "defaults",
    };
    expect((await boot()).problems).toEqual([
      "Your settings file was damaged. Prompter started with default settings and kept the damaged files as settings.damaged-1.json and settings.damaged-2.json.",
    ]);
  });

  it("says when instructions could not be read, and keeps them for the next save", async () => {
    const presets = { version: 3, instructions: CUSTOM_PRESETS.instructions };
    native.entries = { presets };
    native.recovery = {
      keptAs: ["settings.damaged-1.json"],
      restoredFrom: "backup",
    };

    const { library, problems } = await boot();

    expect(library.instructions[0].id).toBe("clearer");
    expect(useInstructionStore.getState().unreadable).toEqual([presets]);
    expect(problems).toEqual([
      expect.stringContaining("settings.damaged-1.json"),
      expect.stringContaining("could not read all of your saved instructions"),
    ]);
  });

  it("says when New chat settings could not be read, and keeps them for the next save", async () => {
    const newChatOverrides = {
      chatgpt: { url: "https://chatgpt.com/new" },
      gemini: { url: "https://evil.invalid/" },
    };
    native.entries = { newChatOverrides };

    const { problems } = await boot();

    expect(useProviderStore.getState()).toMatchObject({
      newChatOverrides: { chatgpt: newChatOverrides.chatgpt },
      unreadableNewChatOverrides: [newChatOverrides],
    });
    expect(problems).toEqual([
      expect.stringContaining("could not read all of your New chat settings"),
    ]);
  });
});
