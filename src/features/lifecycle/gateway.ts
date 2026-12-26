import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  AppLifecycleErrorSchema,
  AppLifecycleStatusSchema,
  MainWindowShownSchema,
  type AppLifecycleError,
  type AppLifecycleStatus,
} from "./model";

export const APP_LIFECYCLE_COMMANDS = {
  getStatus: "get_app_lifecycle_status",
  setLaunchAtLogin: "set_launch_at_login",
} as const;

export const APP_LIFECYCLE_EVENTS = {
  mainWindowShown: "prompter://main-window-shown",
} as const;

export class AppLifecycleProtocolError extends Error {
  constructor(contract: string) {
    super(`Invalid application lifecycle ${contract} response`);
    this.name = "AppLifecycleProtocolError";
  }
}

function parseStatus(value: unknown): AppLifecycleStatus {
  const status = AppLifecycleStatusSchema.safeParse(value).data;
  if (!status) throw new AppLifecycleProtocolError("status");
  return status;
}

export function normalizeAppLifecycleError(
  error: unknown,
): AppLifecycleError {
  return (
    AppLifecycleErrorSchema.safeParse(error).data ?? {
      version: 2,
      code: "launch_at_login_unavailable",
      message: "Prompter could not update Launch at Login. Please try again.",
    }
  );
}

export const appLifecycleGateway = {
  async getStatus(): Promise<AppLifecycleStatus> {
    return parseStatus(await invoke<unknown>(APP_LIFECYCLE_COMMANDS.getStatus));
  },

  async setLaunchAtLogin(enabled: boolean): Promise<AppLifecycleStatus> {
    return parseStatus(
      await invoke<unknown>(APP_LIFECYCLE_COMMANDS.setLaunchAtLogin, {
        enabled,
      }),
    );
  },

  onMainWindowShown(handler: () => void): Promise<UnlistenFn> {
    return listen<unknown>(APP_LIFECYCLE_EVENTS.mainWindowShown, (event) => {
      if (MainWindowShownSchema.safeParse(event.payload).success) handler();
    });
  },
};
