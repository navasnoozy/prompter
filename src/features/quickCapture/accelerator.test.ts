import { describe, expect, it } from "vitest";
import contract from "../../../contracts/ipc.json";
import { readShortcutFromEvent } from "./accelerator";

type PressOptions = {
  code: string;
  shift?: boolean;
  control?: boolean;
  alt?: boolean;
  meta?: boolean;
  repeat?: boolean;
};

function press({
  code,
  shift = false,
  control = false,
  alt = false,
  meta = false,
}: PressOptions): KeyboardEvent {
  return {
    code,
    shiftKey: shift,
    ctrlKey: control,
    altKey: alt,
    metaKey: meta,
  } as KeyboardEvent;
}

function pressAccelerator(accelerator: string): KeyboardEvent {
  const keys = accelerator.split("+");
  return press({
    code: keys.at(-1) ?? "",
    shift: keys.includes("shift"),
    control: keys.includes("control"),
    alt: keys.includes("alt"),
    meta: keys.includes("super"),
  });
}

describe("shortcut recording", () => {
  // The backend's tests read the same list. Both sides have to agree on the
  // exact text, otherwise the saved status would differ from what was just
  // recorded and the UI would visibly correct itself.
  it.each(Object.entries(contract.shortcuts))(
    "writes and shows %s the way the backend does",
    (accelerator, display) => {
      expect(readShortcutFromEvent(pressAccelerator(accelerator))).toEqual({
        kind: "recorded",
        accelerator,
        display,
      });
    },
  );

  it.each(Object.entries(contract.refusedShortcuts))(
    "refuses %s as the backend does",
    (accelerator, reason) => {
      expect(
        readShortcutFromEvent(pressAccelerator(accelerator)),
      ).toMatchObject({ kind: "rejected", reason });
    },
  );

  it("keeps listening while only modifiers are held", () => {
    expect(readShortcutFromEvent(press({ code: "MetaLeft", meta: true }))).toEqual(
      { kind: "pending", display: "⌘" },
    );
    expect(
      readShortcutFromEvent(
        press({ code: "ShiftRight", meta: true, shift: true }),
      ),
    ).toEqual({ kind: "pending", display: "⇧ ⌘" });
  });

  it("refuses combinations that would intercept ordinary typing", () => {
    for (const event of [
      press({ code: "KeyP" }),
      press({ code: "KeyP", shift: true }),
      press({ code: "Space", shift: true }),
    ]) {
      expect(readShortcutFromEvent(event)).toMatchObject({
        kind: "rejected",
        reason: "needs_modifier",
      });
    }
  });

  it("refuses keys the backend's parser cannot express", () => {
    expect(
      readShortcutFromEvent(press({ code: "ContextMenu", meta: true })),
    ).toMatchObject({ kind: "rejected", reason: "unsupported_key" });
    expect(
      readShortcutFromEvent(press({ code: "F13", meta: true })),
    ).toMatchObject({ kind: "rejected", reason: "unsupported_key" });
  });

  it("treats a bare Escape as cancel but allows it with a modifier", () => {
    expect(readShortcutFromEvent(press({ code: "Escape" }))).toEqual({
      kind: "cancelled",
    });
    expect(readShortcutFromEvent(press({ code: "Escape", shift: true }))).toEqual(
      { kind: "cancelled" },
    );
    expect(readShortcutFromEvent(press({ code: "Escape", meta: true }))).toEqual({
      kind: "recorded",
      accelerator: "super+Escape",
      display: "⌘ ⎋",
    });
  });
});
