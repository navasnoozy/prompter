import { openDialog } from "../../shared/dialog";
import { Icon } from "../../shared/Icon";
import { useInstructionStore } from "./store";

export function InstructionList() {
  const instructions = useInstructionStore((state) => state.library.instructions);
  const selectedId = useInstructionStore((state) => state.library.selectedId);
  const select = useInstructionStore((state) => state.select);

  return (
    <section className="sidebar-instructions" aria-label="Instructions">
      <div className="sidebar-section-heading">
        <span>Instructions</span>
        <button
          aria-label="Create instruction"
          onClick={() =>
            openDialog({ kind: "instructionEditor", instructionId: null })
          }
          title="Create instruction"
          type="button"
        >
          <Icon name="plus" size={15} />
        </button>
      </div>

      <div className="preset-list sidebar-preset-list">
        {instructions.map((instruction) => (
          <div
            className={`preset-row ${selectedId === instruction.id ? "selected" : ""}`}
            key={instruction.id}
          >
            <button
              aria-pressed={selectedId === instruction.id}
              className="preset-main"
              onClick={() => select(instruction.id)}
              type="button"
            >
              <span className={`preset-icon ${instruction.color}`}>
                <Icon name="wand" size={16} />
              </span>
              <span>
                <strong>{instruction.name}</strong>
              </span>
            </button>
            <button
              aria-label={`Edit ${instruction.name}`}
              className="edit-preset"
              onClick={() =>
                openDialog({
                  kind: "instructionEditor",
                  instructionId: instruction.id,
                })
              }
              type="button"
            >
              <Icon name="edit" size={14} />
            </button>
          </div>
        ))}
      </div>
    </section>
  );
}
