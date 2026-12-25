import { openDialog } from "../../shared/dialog";
import {
  DEFAULT_SHORTCUT_DISPLAY,
  hasPermissions,
  type QuickCaptureStatus,
} from "./model";
import { useCaptureStore } from "./store";

function messageFor(status: QuickCaptureStatus | null): string {
  if (!status) return "Checking setup…";
  if (status.registration !== "registered") {
    return "Shortcut unavailable. Open Settings.";
  }
  if (!hasPermissions(status)) return "Permission required. Open Settings.";
  return "Prompter copies the selection and opens here.";
}

/** Shows the shortcut and whether it works. Opens Settings when clicked. */
export function QuickCaptureTip() {
  const status = useCaptureStore((state) => state.status);
  const shortcut = status?.shortcut.display ?? DEFAULT_SHORTCUT_DISPLAY;

  return (
    <button
      aria-label="Open Quick Capture settings"
      className="sidebar-tip quick-capture-tip"
      onClick={() => openDialog({ kind: "settings" })}
      type="button"
    >
      <span className="tip-kicker">Quick capture</span>
      <strong>Select text, then press</strong>
      <div className="shortcut-row">
        {shortcut.split(" ").map((key) => (
          <kbd key={key}>{key}</kbd>
        ))}
      </div>
      <small>{messageFor(status)}</small>
    </button>
  );
}
