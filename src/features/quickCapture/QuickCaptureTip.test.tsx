// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { closeDialog, useDialogStore } from "../../shared/dialog";
import type { QuickCaptureStatus } from "./model";
import { QuickCaptureTip } from "./QuickCaptureTip";
import { useCaptureStore } from "./store";

const READY: QuickCaptureStatus = {
  version: 3,
  shortcut: { accelerator: "control+alt+KeyJ", display: "⌃ ⌥ J" },
  registration: "registered",
  permission: "granted",
  accessibility: "granted",
};

describe("QuickCaptureTip", () => {
  beforeEach(closeDialog);
  afterEach(cleanup);

  it.each<[string, QuickCaptureStatus | null]>([
    ["Checking setup…", null],
    ["Prompter copies the selection and opens here.", READY],
    ["Permission required.", { ...READY, permission: "required" }],
    ["Permission required.", { ...READY, accessibility: "required" }],
    ["Shortcut unavailable.", { ...READY, registration: "unavailable" }],
  ])("says %j for the status %j", (message, status) => {
    useCaptureStore.setState({ status });

    render(<QuickCaptureTip />);

    expect(screen.getByRole("button").textContent).toContain(message);
  });

  it("shows the keys of the chosen shortcut and opens Settings", () => {
    useCaptureStore.setState({ status: READY });
    render(<QuickCaptureTip />);

    expect(
      Array.from(document.querySelectorAll("kbd"), (key) => key.textContent),
    ).toEqual(["⌃", "⌥", "J"]);

    fireEvent.click(screen.getByRole("button"));
    expect(useDialogStore.getState().dialog).toEqual({ kind: "settings" });
  });
});
