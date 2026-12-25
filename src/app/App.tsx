import "../styles/index.css";
import { InstructionEditorDialog } from "../features/instructions/InstructionEditorDialog";
import { useAppLifecycle } from "../features/lifecycle/useAppLifecycle";
import { PromptDock } from "../features/providers/PromptDock";
import { ProviderBrowser } from "../features/providers/ProviderBrowser";
import { useEmbeddedProvider } from "../features/providers/useEmbeddedProvider";
import { usePromptPlacement } from "../features/providers/usePromptPlacement";
import { useProviderNavigation } from "../features/providers/useProviderNavigation";
import { useQuickCapture } from "../features/quickCapture/useQuickCapture";
import { SettingsDialog } from "../features/settings/SettingsDialog";
import { useSettingsStore } from "../features/settings/store";
import { useDialogStore } from "../shared/dialog";
import { StatusBar } from "../shared/StatusBar";
import { Sidebar } from "./Sidebar";
import { useAppShortcuts } from "./useAppShortcuts";

// Composition root: binds native events to stores and lays out the shell.
// All state lives in feature stores; no data flows through props here.
function App() {
  useAppLifecycle();
  useQuickCapture();
  usePromptPlacement();
  useProviderNavigation();
  useAppShortcuts();
  const { hostRef } = useEmbeddedProvider();

  const theme = useSettingsStore((state) => state.theme);
  const dialog = useDialogStore((state) => state.dialog);

  return (
    <div className={`app-shell theme-${theme}`}>
      <Sidebar />

      <main className="workspace">
        <ProviderBrowser hostRef={hostRef} />
        <PromptDock />
        <StatusBar />
      </main>

      {dialog?.kind === "instructionEditor" && (
        <InstructionEditorDialog
          instructionId={dialog.instructionId}
          key={dialog.instructionId}
        />
      )}
      {dialog?.kind === "settings" && <SettingsDialog />}
    </div>
  );
}

export default App;
