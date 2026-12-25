import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { useEffect } from "react";
import { placeCurrentPrompt } from "../features/providers/placement";
import { useProviderStore } from "../features/providers/store";
import { isDialogOpen } from "../shared/dialog";
import { z } from "../shared/zod";

export const APP_SHORTCUT_EVENT = "prompter://app-shortcut";

export const AppShortcutActionSchema = z.enum([
  "place_prompt",
  "select_chatgpt",
  "select_gemini",
]);

type AppShortcutAction = z.infer<typeof AppShortcutActionSchema>;

export const AppShortcutEventSchema = z.strictObject({
  version: z.literal(1),
  action: AppShortcutActionSchema,
});

function runAction(action: AppShortcutAction): void {
  if (isDialogOpen()) return;

  if (action === "place_prompt") {
    if (!useProviderStore.getState().isPlacing) void placeCurrentPrompt();
  } else {
    useProviderStore
      .getState()
      .setProvider(action === "select_chatgpt" ? "chatgpt" : "gemini");
  }
}

function attachBrowserFallback(): () => void {
  const handleKeydown = (event: KeyboardEvent) => {
    if (!event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) {
      return;
    }

    const action =
      event.key === "Enter"
        ? "place_prompt"
        : event.key === "1"
          ? "select_chatgpt"
          : event.key === "2"
            ? "select_gemini"
            : null;
    if (!action || isDialogOpen()) return;
    event.preventDefault();
    runAction(action);
  };

  window.addEventListener("keydown", handleKeydown);
  return () => window.removeEventListener("keydown", handleKeydown);
}

// Native application-menu accelerators work regardless of whether the main
// WebView or an embedded provider WebView owns focus. The DOM handler is kept
// only for ordinary-browser development where Tauri events are unavailable.
export function useAppShortcuts(): void {
  useEffect(() => {
    let disposed = false;
    let cleanup: UnlistenFn | null = null;

    void listen<unknown>(APP_SHORTCUT_EVENT, (event) => {
      const { data } = AppShortcutEventSchema.safeParse(event.payload);
      if (data) runAction(data.action);
    }).then(
      (unlisten) => {
        if (disposed) unlisten();
        else cleanup = unlisten;
      },
      () => {
        if (!disposed) cleanup = attachBrowserFallback();
      },
    );

    return () => {
      disposed = true;
      cleanup?.();
    };
  }, []);
}
