// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { settingsGateway, SETTINGS_KEYS } from "../../shared/settingsGateway";
import { PromptDock } from "./PromptDock";
import { initializeProviderStore } from "./store";

describe("PromptDock", () => {
  beforeEach(() => {
    initializeProviderStore("chatgpt");
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  it("offers the providers by their names alone", () => {
    const write = vi.spyOn(settingsGateway, "write").mockResolvedValue(true);
    render(<PromptDock />);

    fireEvent.click(screen.getByRole("button", { name: "Gemini" }));

    expect(
      screen.getByRole("button", { name: "Gemini", pressed: true }),
    ).toBeTruthy();
    expect(
      screen.getByRole("button", { name: "ChatGPT", pressed: false }),
    ).toBeTruthy();
    expect(write).toHaveBeenCalledWith(SETTINGS_KEYS.provider, "gemini");
  });
});
