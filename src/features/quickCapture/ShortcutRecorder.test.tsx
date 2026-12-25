// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { QuickCaptureStatus } from "./model";
import { ShortcutRecorder } from "./ShortcutRecorder";
import { useCaptureStore } from "./store";

const STATUS: QuickCaptureStatus = {
  version: 3,
  shortcut: { accelerator: "control+alt+KeyJ", display: "⌃ ⌥ J" },
  registration: "registered",
  permission: "granted",
  accessibility: "granted",
};
const setShortcut = vi.fn();
const resetShortcut = vi.fn();

function recorder(): HTMLElement {
  return screen.getByRole("button", { name: /Quick Capture shortcut/ });
}

/** Like WebKit, jsdom does not focus a button because it was clicked. */
function click(element: HTMLElement): void {
  fireEvent.mouseDown(element);
  fireEvent.mouseUp(element);
  fireEvent.click(element);
}

/** Returns whether the page may still react to the key. */
function press(code: string, modifiers: KeyboardEventInit = {}): boolean {
  return fireEvent.keyDown(document.activeElement ?? document.body, {
    code,
    ...modifiers,
  });
}

describe("ShortcutRecorder", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useCaptureStore.setState({
      status: STATUS,
      isSavingShortcut: false,
      setShortcut,
      resetShortcut,
    });
    render(
      <>
        <ShortcutRecorder />
        <input aria-label="Something else" />
      </>,
    );
  });

  afterEach(cleanup);

  it("saves the keys that are pressed after a click", () => {
    click(recorder());
    expect(recorder().textContent).toBe("Press the keys you want to use");

    press("MetaLeft", { metaKey: true });
    expect(recorder().textContent).toBe("⌘");
    press("KeyK", { metaKey: true });

    expect(setShortcut).toHaveBeenCalledWith("super+KeyK");
    expect(recorder().textContent).toBe("⌃ ⌥ J");
  });

  it("stops when the user goes somewhere else", () => {
    click(recorder());
    expect(press("KeyA")).toBe(false);

    act(() => screen.getByLabelText("Something else").focus());

    expect(press("KeyA")).toBe(true);
    expect(press("KeyK", { metaKey: true })).toBe(true);
    expect(setShortcut).not.toHaveBeenCalled();
  });

  it("stops on a second click", () => {
    click(recorder());
    click(recorder());

    expect(press("KeyK", { metaKey: true })).toBe(true);
    expect(setShortcut).not.toHaveBeenCalled();
  });

  it("explains a key it cannot use and keeps listening", () => {
    click(recorder());
    press("KeyP");
    expect(screen.getByText(/Hold ⌘, ⌥, or ⌃ together/)).toBeTruthy();

    press("KeyP", { altKey: true });
    expect(setShortcut).toHaveBeenCalledWith("alt+KeyP");
  });

  it("keeps the shortcut on Escape, which the dialog does not see", () => {
    const dialogSaw = vi.fn();
    window.addEventListener("keydown", dialogSaw);

    click(recorder());
    press("Escape");
    window.removeEventListener("keydown", dialogSaw);

    expect(dialogSaw).not.toHaveBeenCalled();
    expect(setShortcut).not.toHaveBeenCalled();
    expect(recorder().textContent).toBe("⌃ ⌥ J");
  });

  it("offers the default only while another shortcut is set", () => {
    click(screen.getByRole("button", { name: "Use default" }));
    expect(resetShortcut).toHaveBeenCalled();

    cleanup();
    useCaptureStore.setState({
      status: {
        ...STATUS,
        shortcut: { accelerator: "shift+super+KeyP", display: "⇧ ⌘ P" },
      },
    });
    render(<ShortcutRecorder />);
    expect(screen.queryByRole("button", { name: "Use default" })).toBeNull();
  });
});
