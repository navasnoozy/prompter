import { z } from "./zod";

export const SettingsRecoverySchema = z.strictObject({
  keptAs: z.array(z.string().min(1)).min(1),
  restoredFrom: z.enum(["backup", "defaults"]),
});

export const SettingsLoadResponseSchema = z.strictObject({
  version: z.literal(2),
  sessionId: z.int().min(1),
  entries: z.record(z.string(), z.unknown()),
  recovery: SettingsRecoverySchema.nullable(),
});

export const ProviderSchema = z.enum(["chatgpt", "gemini"]);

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
  "internal",
]);

export const PromptFilledEventSchema = z.strictObject({
  version: z.literal(1),
  provider: ProviderSchema,
  requestId: z.string().trim().min(1),
});

export const ProviderCommandErrorSchema = z.strictObject({
  version: z.literal(1),
  code: ProviderErrorCodeSchema,
  message: z.string().trim().min(1),
});

export const ProviderErrorEventSchema = z.strictObject({
  version: z.literal(1),
  provider: ProviderSchema,
  requestId: z.string().trim().min(1),
  code: ProviderErrorCodeSchema,
  message: z.string().trim().min(1),
});

export const ProviderNavigationStateSchema = z
  .strictObject({
    version: z.literal(1),
    provider: ProviderSchema,
    generation: z.int().min(0),
    revision: z.int().min(0),
    available: z.boolean(),
    canGoBack: z.boolean(),
    canGoForward: z.boolean(),
    isLoading: z.boolean(),
  })
  .superRefine((navigation, context) => {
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
  });
