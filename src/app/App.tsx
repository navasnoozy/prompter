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
import { useDialogStore } from "../shared/dialog";
import { StatusBar } from "../shared/StatusBar";
import { Sidebar } from "./Sidebar";
import { StartProblems } from "./StartProblems";
import { useAppShortcuts } from "./useAppShortcuts";

type AppProps = {
  startProblems: string[];
};

// Composition root: binds native events to stores and lays out the shell.
// All state lives in feature stores. Only what went wrong before the first
// render comes in as a prop.
function App({ startProblems }: AppProps) {
  useAppLifecycle();
  useQuickCapture();
  usePromptPlacement();
  useProviderNavigation();
  useAppShortcuts();
  const { hostRef } = useEmbeddedProvider();

  const dialog = useDialogStore((state) => state.dialog);

  return (
    <div className="app-shell">
      <Sidebar />

      <main className="workspace">
        <ProviderBrowser hostRef={hostRef} />
        <PromptDock />
        <StartProblems problems={startProblems} />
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
