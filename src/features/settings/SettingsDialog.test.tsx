// @vitest-environment jsdom
import {
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { afterEach, expect, it, vi } from "vitest";
import { SettingsDialog } from "./SettingsDialog";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(() => Promise.resolve()),
}));

afterEach(cleanup);

it("shows and changes the appearance", () => {
  render(<SettingsDialog />);
  const options = within(
    screen.getByRole("group", { name: "Appearance" }),
  ).getAllByRole("button");
  const pressed = () =>
    options
      .filter((option) => option.getAttribute("aria-pressed") === "true")
      .map((option) => option.textContent);

  expect(options.map((option) => option.textContent)).toEqual([
    "System",
    "Light",
    "Dark",
  ]);
  expect(pressed()).toEqual(["System"]);

  fireEvent.click(screen.getByRole("button", { name: "Dark" }));

  expect(pressed()).toEqual(["Dark"]);
});

it("opens the setting of macOS for a steady text cursor", () => {
  render(<SettingsDialog />);

  fireEvent.click(screen.getByRole("button", { name: "Open macOS setting" }));

  expect(invoke).toHaveBeenCalledWith("open_text_cursor_settings");
});
