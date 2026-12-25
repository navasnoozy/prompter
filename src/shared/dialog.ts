import { create } from "zustand";

export type Dialog =
  | { kind: "settings" }
  /** Edits the instruction with this ID, or creates one for `null`. */
  | { kind: "instructionEditor"; instructionId: string | null };

type DialogState = { dialog: Dialog | null };

/**
 * The one dialog the window shows, if any. The provider pane is a native view
 * that covers the page, so it is hidden while this holds a dialog. One that
 * opens in any other way ends up behind the pane.
 */
export const useDialogStore = create<DialogState>()(() => ({ dialog: null }));

export function isDialogOpen(): boolean {
  return useDialogStore.getState().dialog !== null;
}

/** Does nothing while a dialog is open, because that one may hold a draft. */
export function openDialog(dialog: Dialog): void {
  if (!isDialogOpen()) useDialogStore.setState({ dialog });
}

export function closeDialog(): void {
  useDialogStore.setState({ dialog: null });
}
