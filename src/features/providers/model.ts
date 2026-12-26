import type { IconName } from "../../shared/Icon";
import { NonBlankString, z } from "../../shared/zod";

export const ProviderSchema = z.enum(["chatgpt", "gemini"]);

export type Provider = z.infer<typeof ProviderSchema>;

export const PROVIDER_ORDER = ProviderSchema.options;

/** The native side opens the same one while this page is still loading. */
export const DEFAULT_PROVIDER: Provider = "chatgpt";

type ProviderInfo = {
  label: string;
  logo: IconName;
  /**
   * The native side decides where a prompt may go and checks every address
   * again. Settings needs these two to explain a rejected address while the
   * user is still typing it.
   */
  host: string;
  newChatUrl: string;
};

export const PROVIDERS: Record<Provider, ProviderInfo> = {
  chatgpt: {
    label: "ChatGPT",
    logo: "rings",
    host: "chatgpt.com",
    newChatUrl: "https://chatgpt.com/",
  },
  gemini: {
    label: "Gemini",
    logo: "star",
    host: "gemini.google.com",
    newChatUrl: "https://gemini.google.com/app/new",
  },
};

export function getProviderLabel(provider: Provider): string {
  return PROVIDERS[provider].label;
}

/** The room for the pane, as distances from the edges of Prompter's page. */
export type PaneInsets = {
  left: number;
  top: number;
  right: number;
  bottom: number;
};

export const PROVIDER_NAVIGATION_ACTIONS = [
  "back",
  "forward",
  "reload",
  "stop",
] as const;

export type ProviderNavigationAction =
  (typeof PROVIDER_NAVIGATION_ACTIONS)[number];

export type PromptComposition = {
  beforeText: string;
  text: string;
  afterText: string;
};

const ContractVersion = z.literal(1);

export const ProviderNavigationStateSchema = z
  .strictObject({
    version: ContractVersion,
    provider: ProviderSchema,
    generation: z.int().check(z.nonnegative()),
    revision: z.int().check(z.nonnegative()),
    available: z.boolean(),
    canGoBack: z.boolean(),
    canGoForward: z.boolean(),
    isLoading: z.boolean(),
  })
  .check(
    z.superRefine((navigation, context) => {
      const isNeverCreated =
        navigation.generation === 0 && navigation.revision === 0;
      const hasVersionedGeneration =
        navigation.generation > 0 && navigation.revision > 0;

      if (!isNeverCreated && !hasVersionedGeneration) {
        context.addIssue({
          code: "custom",
          message:
            "Navigation generation and revision must both be zero or both be positive.",
        });
      }
      if (navigation.available && !hasVersionedGeneration) {
        context.addIssue({
          code: "custom",
          message: "Available navigation requires a versioned generation.",
        });
      }
      if (
        !navigation.available &&
        (navigation.canGoBack ||
          navigation.canGoForward ||
          navigation.isLoading)
      ) {
        context.addIssue({
          code: "custom",
          message: "Unavailable navigation cannot expose active browser state.",
        });
      }
    }),
  );

export type ProviderNavigationState = z.infer<
  typeof ProviderNavigationStateSchema
>;

export function unavailableProviderNavigationState(
  provider: Provider,
): ProviderNavigationState {
  return {
    version: 1,
    provider,
    generation: 0,
    revision: 0,
    available: false,
    canGoBack: false,
    canGoForward: false,
    isLoading: false,
  };
}

export const ProviderErrorCodeSchema = z.enum([
  "window_missing",
  "webview_missing",
  "webview_operation_failed",
  "invalid_bounds",
  "invalid_request",
  "navigation_blocked",
  "wrong_host",
  "editor_not_found",
  "editor_update_failed",
  "new_chat_unavailable",
  "missing_instruction",
  "missing_text",
  "prompt_too_large",
]);

/**
 * The native side never sends `internal`. It stands for a failure on this
 * side, such as an answer that never came.
 */
export type ProviderErrorCode =
  | z.infer<typeof ProviderErrorCodeSchema>
  | "internal";

export const PromptFilledEventSchema = z.strictObject({
  version: ContractVersion,
  provider: ProviderSchema,
  requestId: NonBlankString,
});

export type PromptFilledEvent = z.infer<typeof PromptFilledEventSchema>;

export const ProviderErrorEventSchema = z.extend(PromptFilledEventSchema, {
  code: ProviderErrorCodeSchema,
  message: NonBlankString,
});

export type ProviderErrorEvent = z.infer<typeof ProviderErrorEventSchema>;

export const ProviderCommandErrorSchema = z.strictObject({
  version: ContractVersion,
  code: ProviderErrorCodeSchema,
  message: NonBlankString,
});

export type ProviderCommandError = {
  version: 1;
  code: ProviderErrorCode;
  message: string;
};
