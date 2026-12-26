import { NonBlankString, z } from "../../shared/zod";

/**
 * Shown only until the real status arrives. Modifiers follow the macOS order
 * (⌃⌥⇧⌘) the backend renders, so the placeholder does not visibly reshuffle.
 */
export const DEFAULT_SHORTCUT_DISPLAY = "⇧ ⌘ P";
/**
 * The backend's canonical spelling of the same default. Used only to decide
 * whether "Use default" is worth offering; the backend owns the actual reset.
 */
export const DEFAULT_ACCELERATOR = "shift+super+KeyP";

const ContractVersion = z.literal(3);

export const PermissionSchema = z.enum(["granted", "required"]);
export const ShortcutRegistrationSchema = z.enum(["registered", "unavailable"]);

export const CaptureErrorCodeSchema = z.enum([
  "permission_required",
  "accessibility_permission_required",
  "invalid_request",
  "clipboard_unavailable",
  "clipboard_changed",
  "clipboard_too_large",
  "shortcut_keys_held",
  "shortcut_invalid",
  "shortcut_unavailable",
  "app_not_responding",
  "copy_failed",
  "copy_timed_out",
  "no_text",
  "selection_too_large",
  "internal",
]);

export const CaptureWarningCodeSchema = z.enum([
  "clipboard_restore_failed",
  "window_unavailable",
]);

export const QuickCaptureStatusSchema = z.strictObject({
  version: ContractVersion,
  shortcut: z.strictObject({
    /** Canonical accelerator, as normalized by the backend. */
    accelerator: NonBlankString,
    /** Ready to render: glyphs in macOS order. */
    display: NonBlankString,
  }),
  registration: ShortcutRegistrationSchema,
  /** Permission to synthesize the ⌘C keystroke. */
  permission: PermissionSchema,
  /** Accessibility trust, granted separately from `permission`. */
  accessibility: PermissionSchema,
});

export type QuickCaptureStatus = z.infer<typeof QuickCaptureStatusSchema>;

/** Every capture needs both. macOS grants them one by one. */
export function hasPermissions(status: QuickCaptureStatus): boolean {
  return status.permission === "granted" && status.accessibility === "granted";
}

/**
 * Captured text is what the native side says it is. A second opinion here on
 * what counts as blank would refuse the whole list of outcomes, and with it
 * every later capture.
 */
const CapturedText = z.string().check(z.minLength(1));

const OutcomeFields = z.strictObject({
  version: ContractVersion,
  requestId: NonBlankString,
  durationMs: z.int().check(z.nonnegative()),
});

export const CaptureOutcomeSchema = z.discriminatedUnion("kind", [
  z.extend(OutcomeFields, {
    kind: z.literal("success"),
    text: CapturedText,
    warnings: z.array(
      z.strictObject({
        code: CaptureWarningCodeSchema,
        message: NonBlankString,
      }),
    ),
  }),
  z.extend(OutcomeFields, {
    kind: z.literal("failure"),
    code: CaptureErrorCodeSchema,
    message: NonBlankString,
    permission: PermissionSchema,
    accessibility: PermissionSchema,
  }),
]);

export type CaptureOutcome = z.infer<typeof CaptureOutcomeSchema>;

export const CaptureReadyEventSchema = z.strictObject({
  version: ContractVersion,
  requestId: NonBlankString,
});

export const ClipboardTextSchema = z.strictObject({
  version: ContractVersion,
  text: CapturedText,
});

export type ClipboardTextPayload = z.infer<typeof ClipboardTextSchema>;

export const CaptureCommandErrorSchema = z.strictObject({
  version: ContractVersion,
  code: CaptureErrorCodeSchema,
  message: NonBlankString,
});

export type CaptureCommandError = z.infer<typeof CaptureCommandErrorSchema>;
