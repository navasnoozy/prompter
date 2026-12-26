import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  PromptFilledEventSchema,
  ProviderCommandErrorSchema,
  ProviderErrorEventSchema,
  ProviderNavigationStateSchema,
  type PaneInsets,
  type PromptComposition,
  type PromptFilledEvent,
  type Provider,
  type ProviderCommandError,
  type ProviderErrorEvent,
  type ProviderNavigationAction,
  type ProviderNavigationState,
} from "./model";
import type { NewChatMatcher } from "./newChat";

export const TAURI_COMMANDS = {
  controlProviderNavigation: "control_provider_navigation",
  getProviderNavigationState: "get_provider_navigation_state",
  openProviderNewChat: "open_provider_new_chat",
  placePrompt: "place_prompt",
  resizeProviderWebview: "resize_provider_webview",
  setProviderVisibility: "set_provider_visibility",
  showProviderWebview: "show_provider_webview",
} as const;

export const TAURI_EVENTS = {
  promptFilled: "prompter://prompt-filled",
  providerError: "prompter://provider-error",
  providerNavigationState: "prompter://provider-navigation-state",
} as const;

function requireProviderNavigationState(
  value: unknown,
  expectedProvider: Provider,
): ProviderNavigationState {
  const navigation = ProviderNavigationStateSchema.safeParse(value).data;
  if (!navigation || navigation.provider !== expectedProvider) {
    throw new Error("The provider browser returned an invalid state.");
  }
  return navigation;
}

export function normalizeProviderError(error: unknown): ProviderCommandError {
  return (
    ProviderCommandErrorSchema.safeParse(error).data ?? {
      version: 1,
      code: "internal",
      message: "Could not reach the provider. Please try again.",
    }
  );
}

/** Settles when the native side has the last layout that was reported. */
let lastReport: Promise<unknown> = Promise.resolve();

export const providerGateway = {
  async getNavigationState(
    provider: Provider,
  ): Promise<ProviderNavigationState> {
    const value = await invoke<unknown>(
      TAURI_COMMANDS.getProviderNavigationState,
      { provider },
    );
    return requireProviderNavigationState(value, provider);
  },

  async controlNavigation(
    provider: Provider,
    generation: number,
    action: ProviderNavigationAction,
  ): Promise<ProviderNavigationState> {
    const value = await invoke<unknown>(
      TAURI_COMMANDS.controlProviderNavigation,
      {
        provider,
        generation,
        action,
      },
    );
    return requireProviderNavigationState(value, provider);
  },

  /** Opens the pane in the room that `resize` reports. */
  show(provider: Provider): Promise<void> {
    return invoke(TAURI_COMMANDS.showProviderWebview, { provider });
  },

  /**
   * Reports the room for a pane, one layout at a time: WebKit can let a call
   * pass an earlier one, and the pane would then keep to the older layout.
   */
  resize(provider: Provider, insets: PaneInsets): Promise<void> {
    const report = lastReport.then(() =>
      invoke<void>(TAURI_COMMANDS.resizeProviderWebview, { provider, insets }),
    );
    lastReport = report.catch(() => undefined);
    return report;
  },

  setVisibility(provider: Provider, visible: boolean): Promise<void> {
    return invoke(TAURI_COMMANDS.setProviderVisibility, { provider, visible });
  },

  placePrompt(
    provider: Provider,
    composition: PromptComposition,
    requestId: string,
    newChat?: { matcher?: NewChatMatcher },
  ): Promise<void> {
    return invoke(TAURI_COMMANDS.placePrompt, {
      provider,
      composition,
      requestId,
      // Absent rather than null: the native argument is an `Option`, and
      // omitting it is what asks for "fill the conversation that is open".
      ...(newChat ? { newChat } : {}),
    });
  },

  openNewChat(provider: Provider, url?: string): Promise<void> {
    return invoke(TAURI_COMMANDS.openProviderNewChat, {
      provider,
      ...(url ? { url } : {}),
    });
  },

  onPromptFilled(
    handler: (payload: PromptFilledEvent) => void,
  ): Promise<UnlistenFn> {
    return listen<unknown>(TAURI_EVENTS.promptFilled, (event) => {
      const { data } = PromptFilledEventSchema.safeParse(event.payload);
      if (data) handler(data);
    });
  },

  onProviderError(
    handler: (payload: ProviderErrorEvent) => void,
  ): Promise<UnlistenFn> {
    return listen<unknown>(TAURI_EVENTS.providerError, (event) => {
      const { data } = ProviderErrorEventSchema.safeParse(event.payload);
      if (data) handler(data);
    });
  },

  onNavigationState(
    handler: (payload: ProviderNavigationState) => void,
  ): Promise<UnlistenFn> {
    return listen<unknown>(TAURI_EVENTS.providerNavigationState, (event) => {
      const { data } = ProviderNavigationStateSchema.safeParse(event.payload);
      if (data) handler(data);
    });
  },
};
