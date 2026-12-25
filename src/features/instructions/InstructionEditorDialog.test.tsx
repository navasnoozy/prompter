// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { closeDialog, openDialog, useDialogStore } from "../../shared/dialog";
import { settingsGateway } from "../../shared/settingsGateway";
import { InstructionEditorDialog } from "./InstructionEditorDialog";
import { InstructionList } from "./InstructionList";
import type { InstructionPreset } from "./model";
import { initializeInstructionStore, useInstructionStore } from "./store";

const CLEARER: InstructionPreset = {
  id: "clearer",
  name: "Clearer",
  beforeText: "Rewrite clearly",
  afterText: "Only the text",
  color: "violet",
};
const SHORTER: InstructionPreset = { ...CLEARER, id: "shorter", name: "Shorter" };

/** The list with the dialog it opens, as in the app. */
function Instructions() {
  const dialog = useDialogStore((state) => state.dialog);
  return (
    <>
      <InstructionList />
      {dialog?.kind === "instructionEditor" && (
        <InstructionEditorDialog instructionId={dialog.instructionId} />
      )}
    </>
  );
}

function press(name: string): HTMLElement {
  const button = screen.getByRole("button", { name });
  button.focus();
  fireEvent.click(button);
  return button;
}

function type(label: string, value: string): void {
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
}

function pressEscape(options: KeyboardEventInit = {}): void {
  fireEvent.keyDown(document.activeElement ?? document.body, {
    key: "Escape",
    ...options,
  });
}

function valueOf(label: string): string {
  return screen.getByLabelText<HTMLInputElement>(label).value;
}

function names(): string[] {
  return useInstructionStore
    .getState()
    .library.instructions.map(({ name }) => name);
}

describe("InstructionEditorDialog", () => {
  beforeEach(() => {
    vi.spyOn(settingsGateway, "writeMany").mockResolvedValue(true);
    initializeInstructionStore(
      { instructions: [CLEARER, SHORTER], unreadable: [] },
      "clearer",
    );
    closeDialog();
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  it("creates an instruction, closes, and returns to the button", () => {
    render(<Instructions />);
    const opener = press("Create instruction");

    expect(document.activeElement).toBe(screen.getByLabelText("Name"));
    type("Name", "Friendly");
    type("Instruction before text", "Rewrite warmly");
    press("Save instruction");

    expect(names()).toEqual(["Clearer", "Shorter", "Friendly"]);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(opener);
  });

  it("edits the instruction whose button was pressed", () => {
    render(<Instructions />);
    press("Edit Shorter");

    expect(valueOf("Name")).toBe("Shorter");
    expect(valueOf("Instruction after text (optional)")).toBe("Only the text");
    type("Name", "Much shorter");
    press("Save instruction");

    expect(names()).toEqual(["Clearer", "Much shorter"]);
  });

  it("deletes the instruction and closes", () => {
    render(<Instructions />);
    press("Edit Shorter");

    press("Delete");
    expect(names()).toEqual(["Clearer", "Shorter"]);
    press("Confirm delete");

    expect(names()).toEqual(["Clearer"]);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("does not delete on a double click", () => {
    render(<Instructions />);
    press("Edit Shorter");

    const button = screen.getByRole("button", { name: "Delete" });
    fireEvent.click(button);
    fireEvent.click(button);

    expect(names()).toEqual(["Clearer", "Shorter"]);
    expect(screen.getByText(/Delete “Shorter”\?/)).toBeTruthy();
  });

  it("closes at once when there is nothing to lose", () => {
    render(<Instructions />);
    press("Edit Shorter");

    pressEscape();

    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it.each([
    ["Escape", "Name", () => pressEscape()],
    ["Close", "Instruction before text", () => press("Close")],
    ["Cancel", "Instruction after text (optional)", () => press("Cancel")],
  ])("asks before %s drops a change of “%s”", (_, field, leave) => {
    render(<Instructions />);
    const opener = press("Edit Shorter");
    type(field, "Much shorter");

    leave();
    expect(document.activeElement?.textContent).toBe("Keep editing");
    expect(screen.queryByRole("button", { name: "Save instruction" })).toBeNull();
    press("Discard changes");

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(useInstructionStore.getState().library.instructions).toEqual([
      CLEARER,
      SHORTER,
    ]);
    expect(document.activeElement).toBe(opener);
  });

  it("returns to the text that was being edited", () => {
    render(<Instructions />);
    press("Edit Shorter");
    const field = screen.getByLabelText("Instruction before text");
    field.focus();
    type("Instruction before text", "Half a sentence");

    pressEscape();
    // Holding the key down must not answer the question that it raised.
    pressEscape({ repeat: true });
    expect(screen.getByText("Discard your changes?")).toBeTruthy();

    pressEscape();
    expect(screen.queryByText("Discard your changes?")).toBeNull();
    expect(document.activeElement).toBe(field);
    expect(valueOf("Instruction before text")).toBe("Half a sentence");
  });

  it("reports whitespace-only required fields and stays open", () => {
    render(<Instructions />);
    press("Create instruction");

    type("Name", "   ");
    type("Instruction before text", "\n  ");
    press("Save instruction");

    expect(screen.getByRole("alert").textContent).toContain(
      "Enter a name and an instruction",
    );
    expect(screen.getByLabelText("Name").getAttribute("aria-invalid")).toBe(
      "true",
    );
    expect(names()).toEqual(["Clearer", "Shorter"]);
  });

  it("restores focus to the opener when cancelled", () => {
    render(<Instructions />);
    const opener = press("Create instruction");

    press("Cancel");

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(opener);
  });

  it("keeps the draft when something else asks for a dialog", () => {
    render(<Instructions />);
    press("Create instruction");
    type("Name", "My careful draft");

    openDialog({ kind: "settings" });

    expect(valueOf("Name")).toBe("My careful draft");
  });
});
