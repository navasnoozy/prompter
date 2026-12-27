import { create } from "zustand";
import { publishNotice } from "../../shared/notices";
import { appLifecycleGateway, normalizeAppLifecycleError } from "./gateway";
import type { AppLifecycleStatus } from "./model";

type LifecycleState = {
  status: AppLifecycleStatus | null;
  /** Never goes back to false, so an answer from before cannot undo it. */
  mainWindowShown: boolean;
  isUpdatingLaunchAtLogin: boolean;
  refreshStatus: () => Promise<void>;
  setLaunchAtLogin: (enabled: boolean) => Promise<void>;
  openTextCursorSettings: () => Promise<void>;
};

let statusRequestGeneration = 0;
let launchUpdateGeneration = 0;

function invalidateStatusRequests(): void {
  statusRequestGeneration += 1;
}

function adopt(status: AppLifecycleStatus) {
  return (state: LifecycleState) => ({
    status,
    mainWindowShown: state.mainWindowShown || status.mainWindowShown,
  });
}

export const useLifecycleStore = create<LifecycleState>()((set, get) => ({
  status: null,
  mainWindowShown: false,
  isUpdatingLaunchAtLogin: false,

  refreshStatus: async () => {
    const generation = ++statusRequestGeneration;
    try {
      const status = await appLifecycleGateway.getStatus();
      if (generation === statusRequestGeneration) set(adopt(status));
    } catch {
      // The next window focus retries; the UI treats null as "checking".
    }
  },

  setLaunchAtLogin: async (enabled) => {
    const generation = ++launchUpdateGeneration;
    invalidateStatusRequests();
    set({ isUpdatingLaunchAtLogin: true });
    try {
      const status = await appLifecycleGateway.setLaunchAtLogin(enabled);
      if (generation !== launchUpdateGeneration) return;

      invalidateStatusRequests();
      set(adopt(status));
      publishNotice(
        "success",
        enabled
          ? "Prompter will start quietly when you log in"
          : "Launch at Login is off",
      );
    } catch (error) {
      if (generation !== launchUpdateGeneration) return;
      publishNotice(
        "error",
        normalizeAppLifecycleError(error, "launch_at_login_unavailable")
          .message,
      );
      await get().refreshStatus();
    } finally {
      if (generation === launchUpdateGeneration) {
        set({ isUpdatingLaunchAtLogin: false });
      }
    }
  },

  openTextCursorSettings: async () => {
    try {
      await appLifecycleGateway.openTextCursorSettings();
    } catch (error) {
      publishNotice(
        "error",
        normalizeAppLifecycleError(error, "system_settings_unavailable")
          .message,
      );
    }
  },
}));
