// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, expect, it, vi } from "vitest";
import { ModalBackdrop } from "./ModalBackdrop";

const onClose = vi.fn<(text: string) => void>();

function Dialog() {
  const [text, setText] = useState("");
  return (
    // A new function on every render, as in a dialog that knows its draft.
    <ModalBackdrop onClose={() => onClose(text)}>
      <input
        aria-label="Name"
        onChange={(event) => setText(event.target.value)}
        value={text}
      />
      <button type="button">Save</button>
      <div hidden>
        <button type="button">Not offered now</button>
      </div>
    </ModalBackdrop>
  );
}

function App({ open }: { open: boolean }) {
  return (
    <>
      <button type="button">Open</button>
      {open && <Dialog />}
    </>
  );
}

function openFromButton() {
  const { rerender } = render(<App open={false} />);
  const opener = screen.getByRole("button", { name: "Open" });
  opener.focus();
  rerender(<App open />);
  return { opener, close: () => rerender(<App open={false} />) };
}

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

it("holds the focus while it is open and gives it back afterwards", () => {
  const { opener, close } = openFromButton();
  const name = screen.getByLabelText("Name");
  const save = screen.getByRole("button", { name: "Save" });
  expect(document.activeElement).toBe(name);

  fireEvent.keyDown(name, { key: "Tab", shiftKey: true });
  expect(document.activeElement).toBe(save);
  fireEvent.keyDown(save, { key: "Tab" });
  expect(document.activeElement).toBe(name);

  close();
  expect(document.activeElement).toBe(opener);
});

it("leaves the focus alone while the user types", () => {
  openFromButton();
  const save = screen.getByRole("button", { name: "Save" });
  save.focus();

  fireEvent.change(screen.getByLabelText("Name"), { target: { value: "a" } });

  expect(document.activeElement).toBe(save);
});

it("closes on Escape with what the dialog knows by then", () => {
  openFromButton();
  fireEvent.change(screen.getByLabelText("Name"), { target: { value: "ab" } });

  fireEvent.keyDown(document.body, { key: "Escape" });

  expect(onClose).toHaveBeenCalledExactlyOnceWith("ab");
});

it.each([
  ["during the composition", { isComposing: true }],
  ["right after it, as WebKit does", { keyCode: 229 }],
])("leaves Escape to the input method %s", (_, event) => {
  openFromButton();

  fireEvent.keyDown(screen.getByLabelText("Name"), { key: "Escape", ...event });

  expect(onClose).not.toHaveBeenCalled();
});
