import { beforeEach, describe, expect, it, vi } from "vitest";
import { useNoticeStore } from "../../shared/notices";
import { settingsGateway } from "../../shared/settingsGateway";
import { initializeSettingsStore, useSettingsStore } from "./store";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

const save = vi.spyOn(settingsGateway, "write").mockResolvedValue(true);

describe("appearance", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    invoke.mockResolvedValue(null);
  });

  it.each([
    ["system", null],
    ["light", "light"],
    ["dark", "dark"],
  ] as const)("applies and saves the choice %s", (theme, forced) => {
    useSettingsStore.getState().setTheme(theme);

    expect(useSettingsStore.getState().theme).toBe(theme);
    expect(invoke).toHaveBeenCalledWith("plugin:app|set_app_theme", {
      theme: forced,
    });
    expect(save).toHaveBeenCalledWith("theme", theme);
  });

  it("says so when the choice cannot be applied, and still saves it", async () => {
    invoke.mockRejectedValue("not allowed");

    useSettingsStore.getState().setTheme("dark");

    await vi.waitFor(() =>
      expect(useNoticeStore.getState().notice).toMatchObject({
        kind: "error",
        message: "The appearance could not be changed: not allowed",
      }),
    );
    expect(save).toHaveBeenCalledWith("theme", "dark");
  });

  it.each([
    ["light", "light"],
    ["dark", "dark"],
    ["system", "system"],
    ["sepia", "system"],
    [undefined, "system"],
  ])("reads the saved choice %s as %s, without applying it", (saved, theme) => {
    initializeSettingsStore(saved);

    expect(useSettingsStore.getState().theme).toBe(theme);
    expect(invoke).not.toHaveBeenCalled();
    expect(save).not.toHaveBeenCalled();
  });
});
