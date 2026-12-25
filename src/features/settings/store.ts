import { create } from "zustand";
import { settingsGateway, SETTINGS_KEYS } from "../../shared/settingsGateway";
import { setAppearance } from "../../shared/windowGateway";
import { ThemeSchema, type Theme } from "./model";

type SettingsState = {
  theme: Theme;
  setTheme: (theme: Theme) => void;
};

export const useSettingsStore = create<SettingsState>()((set) => ({
  theme: "system",
  setTheme: (theme) => {
    set({ theme });
    setAppearance(theme === "system" ? null : theme);
    void settingsGateway.write(SETTINGS_KEYS.theme, theme);
  },
}));

/**
 * Only remembers the choice. The native side has applied it before the window
 * was shown, and it also treats anything but a known choice as `system`.
 */
export function initializeSettingsStore(storedTheme: unknown): void {
  useSettingsStore.setState({
    theme: ThemeSchema.safeParse(storedTheme).data ?? "system",
  });
}
