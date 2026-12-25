import { InstructionList } from "../features/instructions/InstructionList";
import { ProviderNavigationCapsule } from "../features/providers/ProviderNavigationCapsule";
import { useProviderStore } from "../features/providers/store";
import { QuickCaptureTip } from "../features/quickCapture/QuickCaptureTip";
import { openDialog } from "../shared/dialog";
import { Icon } from "../shared/Icon";
import { beginWindowDrag } from "../shared/windowGateway";

export function Sidebar() {
  const provider = useProviderStore((state) => state.provider);
  const panelOpen = useProviderStore((state) => state.panelOpen);
  const isPlacing = useProviderStore((state) => state.isPlacing);
  const navigation = useProviderStore(
    (state) => state.navigationByProvider[provider],
  );

  return (
    <aside className="sidebar">
      {/* macOS draws the traffic lights over this strip once the title bar is
          an overlay, and an overlay title bar leaves the window with no drag
          handle of its own, so this is also the only place it can be moved
          from. It carries the wordmark the hidden native title gave up. */}
      <div
        className="sidebar-titlebar"
        onMouseDown={(event) => {
          if (event.button !== 0) return;
          // Stops the press from starting a text selection under the drag.
          event.preventDefault();
          beginWindowDrag();
        }}
      >
        <span className="sidebar-wordmark">Prompter</span>
      </div>

      <div className="sidebar-navigation">
        {panelOpen && navigation.available && (
          <ProviderNavigationCapsule
            isPlacing={isPlacing}
            key={`${provider}-${navigation.generation}`}
            navigation={navigation}
            provider={provider}
          />
        )}
      </div>

      <InstructionList />
      <QuickCaptureTip />

      <button
        className="nav-item settings-link"
        onClick={() => openDialog({ kind: "settings" })}
        type="button"
      >
        <Icon name="settings" />
        <span>Settings</span>
      </button>
    </aside>
  );
}
