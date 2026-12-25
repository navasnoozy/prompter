import { beforeEach, describe, expect, it } from "vitest";
import {
  closeDialog,
  isDialogOpen,
  openDialog,
  useDialogStore,
} from "./dialog";

describe("the dialog of the window", () => {
  beforeEach(closeDialog);

  it("opens one dialog and closes it", () => {
    expect(isDialogOpen()).toBe(false);

    openDialog({ kind: "settings" });
    expect(isDialogOpen()).toBe(true);

    closeDialog();
    expect(isDialogOpen()).toBe(false);
  });

  it("keeps the open dialog when another one is asked for", () => {
    const editor = { kind: "instructionEditor", instructionId: "a" } as const;
    openDialog(editor);

    openDialog({ kind: "settings" });
    openDialog({ kind: "instructionEditor", instructionId: "b" });

    expect(useDialogStore.getState().dialog).toEqual(editor);
  });
});
