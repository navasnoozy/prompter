import { describe, expect, it } from "vitest";
import {
  CaptureCommandErrorSchema,
  CaptureOutcomeSchema,
  CaptureReadyEventSchema,
  ClipboardTextSchema,
  QuickCaptureStatusSchema,
} from "./model";

function accepts(
  schema: { safeParse: (value: unknown) => { success: boolean } },
  value: unknown,
): boolean {
  return schema.safeParse(value).success;
}

describe("Quick Capture native contracts", () => {
  it("parses a valid status and rejects unknown versions", () => {
    const status = {
      version: 3,
      shortcut: {
        accelerator: "shift+super+KeyP",
        display: "⇧ ⌘ P",
      },
      registration: "registered",
      permission: "granted",
      accessibility: "granted",
    };

    expect(QuickCaptureStatusSchema.parse(status)).toEqual(status);
    // A build that still speaks the previous contract must be refused rather
    // than parsed with a shortcut field that no longer means the same thing.
    expect(accepts(QuickCaptureStatusSchema, { ...status, version: 2 })).toBe(
      false,
    );
    // Accessibility trust is reported separately from keystroke permission, so
    // a status that only carries the latter is no longer a valid status.
    expect(
      accepts(QuickCaptureStatusSchema, {
        version: 3,
        shortcut: status.shortcut,
        registration: "registered",
        permission: "granted",
      }),
    ).toBe(false);
  });

  it("preserves exact multiline Unicode text from a success outcome", () => {
    const outcome = {
      kind: "success",
      version: 3,
      requestId: "capture-1",
      text: "First line\n✨ രണ്ടാം വരി",
      warnings: [],
      durationMs: 75,
    };

    expect(CaptureOutcomeSchema.parse(outcome)).toEqual(outcome);
  });

  it("leaves it to the native side what counts as text", () => {
    const text = "\uFEFF";

    expect(
      accepts(CaptureOutcomeSchema, {
        kind: "success",
        version: 3,
        requestId: "capture-1",
        text,
        warnings: [],
        durationMs: 75,
      }),
    ).toBe(true);
    expect(accepts(ClipboardTextSchema, { version: 3, text })).toBe(true);
  });

  it("rejects malformed outcomes and unknown error codes", () => {
    expect(
      accepts(CaptureOutcomeSchema, {
        kind: "failure",
        version: 3,
        requestId: "capture-2",
        code: "raw_native_error",
        message: "Do not expose this",
        permission: "required",
        accessibility: "granted",
        durationMs: 20,
      }),
    ).toBe(false);
    expect(
      accepts(CaptureOutcomeSchema, { kind: "success", version: 3 }),
    ).toBe(false);
  });

  it("validates notification, clipboard, and command-error payloads", () => {
    expect(
      CaptureReadyEventSchema.parse({ version: 3, requestId: "capture-3" }),
    ).toEqual({ version: 3, requestId: "capture-3" });
    expect(
      ClipboardTextSchema.parse({ version: 3, text: "Clipboard text" }),
    ).toEqual({ version: 3, text: "Clipboard text" });
    expect(
      CaptureCommandErrorSchema.parse({
        version: 3,
        code: "accessibility_permission_required",
        message: "Accessibility permission required",
      }),
    ).toEqual({
      version: 3,
      code: "accessibility_permission_required",
      message: "Accessibility permission required",
    });
  });
});
