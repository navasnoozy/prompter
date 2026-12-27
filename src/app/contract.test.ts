import { invoke } from "@tauri-apps/api/core";
import { describe, expect, expectTypeOf, it, vi } from "vitest";
import contract from "../../contracts/ipc.json";
import capability from "../../src-tauri/capabilities/default.json";
import {
  APP_LIFECYCLE_COMMANDS,
  APP_LIFECYCLE_EVENTS,
  appLifecycleGateway,
} from "../features/lifecycle/gateway";
import {
  AppLifecycleErrorCodeSchema,
  AppLifecycleErrorSchema,
  AppLifecycleStatusSchema,
  LaunchAtLoginSchema,
  MainWindowShownSchema,
} from "../features/lifecycle/model";
import {
  providerGateway,
  TAURI_COMMANDS,
  TAURI_EVENTS,
} from "../features/providers/gateway";
import {
  DEFAULT_PROVIDER,
  PROVIDER_NAVIGATION_ACTIONS,
  PROVIDERS,
  PromptFilledEventSchema,
  ProviderCommandErrorSchema,
  ProviderErrorCodeSchema,
  ProviderErrorEventSchema,
  ProviderNavigationStateSchema,
  ProviderSchema,
  type PaneInsets,
  type PromptComposition,
} from "../features/providers/model";
import {
  ALLOWED_PLAIN_ATTRIBUTES,
  MAX_ATTRIBUTE_NAME_BYTES,
  MAX_ATTRIBUTES,
  MAX_SIGNAL_BYTES,
  MAX_URL_BYTES,
  NewChatMatcherSchema,
} from "../features/providers/newChat";
import { MAX_PROMPT_BYTES } from "../features/providers/prompt";
import { MIN_PROVIDER_SIZE } from "../features/providers/useEmbeddedProvider";
import {
  QUICK_CAPTURE_COMMANDS,
  QUICK_CAPTURE_EVENTS,
  quickCaptureGateway,
} from "../features/quickCapture/gateway";
import {
  CaptureCommandErrorSchema,
  CaptureErrorCodeSchema,
  CaptureOutcomeSchema,
  CaptureReadyEventSchema,
  CaptureWarningCodeSchema,
  ClipboardTextSchema,
  DEFAULT_ACCELERATOR,
  DEFAULT_SHORTCUT_DISPLAY,
  PermissionSchema,
  QuickCaptureStatusSchema,
  ShortcutRegistrationSchema,
} from "../features/quickCapture/model";
import { ThemeSchema } from "../features/settings/model";
import {
  RestoredFromSchema,
  SETTINGS_COMMANDS,
  SETTINGS_KEYS,
  settingsGateway,
  SettingsLoadResponseSchema,
} from "../shared/settingsGateway";
import { WINDOW_COMMANDS } from "../shared/windowGateway";
import type { z } from "../shared/zod";
import {
  APP_SHORTCUT_EVENT,
  AppShortcutActionSchema,
  AppShortcutEventSchema,
} from "./useAppShortcuts";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const APP_COMMANDS = [
  ...Object.values(APP_LIFECYCLE_COMMANDS),
  ...Object.values(QUICK_CAPTURE_COMMANDS),
  ...Object.values(SETTINGS_COMMANDS),
  ...Object.values(TAURI_COMMANDS),
];

function sorted(lists: Record<string, readonly string[]>) {
  return Object.fromEntries(
    Object.entries(lists).map(([name, values]) => [name, [...values].sort()]),
  );
}

function parsed(
  schemas: Record<string, z.ZodMiniType>,
  examples: Record<string, unknown>,
) {
  return Object.fromEntries(
    Object.entries(schemas).map(([name, schema]) => [
      name,
      schema.parse(examples[name]),
    ]),
  );
}

// The tests in `src-tauri` compare the native side with the same file. See
// `src-tauri/src/contract.rs`.
describe("contracts/ipc.json", () => {
  it("holds every command with the arguments the frontend sends", async () => {
    const { place_prompt, resize_provider_webview } = contract.commands;
    const { insets } = resize_provider_webview;
    const { composition, newChat } = place_prompt;
    // The type check compares these two, not the test run.
    expectTypeOf(insets).toEqualTypeOf<PaneInsets>();
    expectTypeOf(composition).toEqualTypeOf<PromptComposition>();

    const sent: Record<string, unknown> = {};
    vi.mocked(invoke).mockImplementation((command, args = {}) => {
      sent[command] = args;
      return Promise.resolve(
        command === SETTINGS_COMMANDS.load ? contract.replies.settings : null,
      );
    });

    // Saving needs the session that loading starts.
    await settingsGateway.load();
    // Most of these want a reply. Here only what they send matters.
    await Promise.allSettled([
      settingsGateway.write("theme", "dark"),
      providerGateway.getNavigationState("chatgpt"),
      providerGateway.controlNavigation("chatgpt", 1, "reload"),
      providerGateway.show("chatgpt"),
      providerGateway.resize("chatgpt", insets),
      providerGateway.setVisibility("chatgpt", true),
      providerGateway.placePrompt("chatgpt", composition, "request-1", {
        matcher: NewChatMatcherSchema.parse(newChat.matcher),
      }),
      providerGateway.openNewChat(
        "gemini",
        "https://gemini.google.com/app/new",
      ),
      quickCaptureGateway.getStatus(),
      quickCaptureGateway.requestPermission(),
      quickCaptureGateway.openSystemSettings(),
      quickCaptureGateway.retryRegistration(),
      quickCaptureGateway.setShortcut("shift+super+KeyP"),
      quickCaptureGateway.resetShortcut(),
      quickCaptureGateway.readClipboardText(),
      quickCaptureGateway.listPendingOutcomes(),
      quickCaptureGateway.acknowledgeOutcomes(["capture-1"]),
      appLifecycleGateway.getStatus(),
      appLifecycleGateway.setLaunchAtLogin(true),
      appLifecycleGateway.openTextCursorSettings(),
    ]);

    expect(sent).toEqual(contract.commands);
    expect(Object.keys(sent).sort()).toEqual([...APP_COMMANDS].sort());
  });

  it("lists the keys, states and codes the frontend uses", () => {
    expect(
      sorted({
        settingsKey: Object.values(SETTINGS_KEYS),
        theme: ThemeSchema.options,
        settingsRestoredFrom: RestoredFromSchema.options,
        appShortcutAction: AppShortcutActionSchema.options,
        appLifecycleErrorCode: AppLifecycleErrorCodeSchema.options,
        launchAtLogin: LaunchAtLoginSchema.options,
        provider: ProviderSchema.options,
        providerNavigationAction: PROVIDER_NAVIGATION_ACTIONS,
        providerErrorCode: ProviderErrorCodeSchema.options,
        newChatAttribute: ALLOWED_PLAIN_ATTRIBUTES,
        permission: PermissionSchema.options,
        shortcutRegistration: ShortcutRegistrationSchema.options,
        captureErrorCode: CaptureErrorCodeSchema.options,
        captureWarningCode: CaptureWarningCodeSchema.options,
      }),
    ).toEqual(sorted(contract.values));
  });

  it("holds the provider that opens unless another one was saved", () => {
    expect({ provider: DEFAULT_PROVIDER }).toEqual(contract.defaults);
  });

  it("holds the limits and addresses the frontend checks", () => {
    expect({
      promptBytes: MAX_PROMPT_BYTES,
      providerPaneSize: MIN_PROVIDER_SIZE,
      newChatSignalBytes: MAX_SIGNAL_BYTES,
      newChatAttributeNameBytes: MAX_ATTRIBUTE_NAME_BYTES,
      newChatAttributes: MAX_ATTRIBUTES,
      newChatUrlBytes: MAX_URL_BYTES,
    }).toEqual(contract.limits);
    expect(PROVIDERS).toMatchObject(contract.providers);
  });

  it("holds every event, reply and error as the frontend reads it", () => {
    expect(
      parsed(
        {
          [APP_LIFECYCLE_EVENTS.mainWindowShown]: MainWindowShownSchema,
          [APP_SHORTCUT_EVENT]: AppShortcutEventSchema,
          [QUICK_CAPTURE_EVENTS.ready]: CaptureReadyEventSchema,
          [TAURI_EVENTS.promptFilled]: PromptFilledEventSchema,
          [TAURI_EVENTS.providerError]: ProviderErrorEventSchema,
          [TAURI_EVENTS.providerNavigationState]: ProviderNavigationStateSchema,
        },
        contract.events,
      ),
    ).toEqual(contract.events);
    expect(
      parsed(
        {
          settings: SettingsLoadResponseSchema,
          appLifecycleStatus: AppLifecycleStatusSchema,
          quickCaptureStatus: QuickCaptureStatusSchema,
          captureSuccess: CaptureOutcomeSchema,
          captureFailure: CaptureOutcomeSchema,
          clipboardText: ClipboardTextSchema,
        },
        contract.replies,
      ),
    ).toEqual(contract.replies);
    expect(
      parsed(
        {
          appLifecycle: AppLifecycleErrorSchema,
          provider: ProviderCommandErrorSchema,
          quickCapture: CaptureCommandErrorSchema,
        },
        contract.errors,
      ),
    ).toEqual(contract.errors);
  });

  it("holds the shortcut the frontend shows before it has a status", () => {
    expect(contract.replies.quickCaptureStatus.shortcut).toEqual({
      accelerator: DEFAULT_ACCELERATOR,
      display: DEFAULT_SHORTCUT_DISPLAY,
    });
  });
});

// The app rejects a command without a permission, and only when it is called.
it("may call every command it uses", () => {
  const commands = [...APP_COMMANDS, ...Object.values(WINDOW_COMMANDS)];
  const needed = commands.map((command) =>
    command
      .replace(/^plugin:(.+)\|/, "core:$1:")
      .replace(/[^:]+$/, (name) => `allow-${name.replaceAll("_", "-")}`),
  );

  expect(needed).toContain("core:window:allow-start-dragging");
  expect(capability.permissions).toEqual(expect.arrayContaining(needed));
});
