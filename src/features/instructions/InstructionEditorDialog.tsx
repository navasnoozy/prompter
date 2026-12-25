import { useState, type FormEvent } from "react";
import { closeDialog } from "../../shared/dialog";
import { Icon } from "../../shared/Icon";
import { ModalBackdrop } from "../../shared/ModalBackdrop";
import type { InstructionDraft } from "./model";
import { useInstructionStore } from "./store";

const TITLE_ID = "instruction-editor-title";
const VALIDATION_ID = "instruction-editor-validation";
const MAX_NAME_LENGTH = 100;
const MAX_INSTRUCTION_LENGTH = 100_000;

const NEW_DRAFT: InstructionDraft = {
  name: "",
  beforeText: "",
  afterText: "",
  color: "rose",
};

type InstructionEditorDialogProps = {
  /** The instruction to edit, or `null` to create one. */
  instructionId: string | null;
};

export function InstructionEditorDialog({
  instructionId,
}: InstructionEditorDialogProps) {
  const instructions = useInstructionStore((state) => state.library.instructions);
  const saveDraft = useInstructionStore((state) => state.saveDraft);
  const deleteInstruction = useInstructionStore(
    (state) => state.deleteInstruction,
  );

  const canDelete = instructions.length > 1;
  const [draft, setDraft] = useState<InstructionDraft>(
    () => instructions.find(({ id }) => id === instructionId) ?? NEW_DRAFT,
  );
  const [confirmingDelete, setConfirmingDelete] = useState(false);
  const [validationError, setValidationError] = useState<string | null>(null);

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!draft.name.trim() || !draft.beforeText.trim()) {
      setValidationError(
        "Enter a name and an instruction to place before the source text.",
      );
      return;
    }
    if (draft.name.length > MAX_NAME_LENGTH) {
      setValidationError(
        `The name must be ${MAX_NAME_LENGTH} characters or fewer.`,
      );
      return;
    }
    if (
      draft.beforeText.length > MAX_INSTRUCTION_LENGTH ||
      draft.afterText.length > MAX_INSTRUCTION_LENGTH
    ) {
      setValidationError(
        "Each instruction field must be 100,000 characters or fewer.",
      );
      return;
    }
    if (saveDraft(draft)) closeDialog();
  }

  function remove(id: string) {
    deleteInstruction(id);
    closeDialog();
  }

  return (
    <ModalBackdrop onClose={closeDialog}>
      <form
        aria-labelledby={TITLE_ID}
        aria-modal="true"
        className="preset-modal instruction-editor-modal"
        onSubmit={submit}
        role="dialog"
      >
        <div className="modal-header">
          <div>
            <p className="eyebrow">Custom behaviour</p>
            <h2 id={TITLE_ID}>
              {instructionId === null ? "Create instruction" : "Edit instruction"}
            </h2>
          </div>
          <button
            aria-label="Close"
            className="icon-button"
            onClick={closeDialog}
            type="button"
          >
            <Icon name="close" />
          </button>
        </div>

        <label>
          Name
          <input
            aria-describedby={validationError ? VALIDATION_ID : undefined}
            aria-invalid={Boolean(validationError && !draft.name.trim())}
            autoFocus
            maxLength={MAX_NAME_LENGTH}
            onChange={(event) => {
              setValidationError(null);
              setDraft((current) => ({
                ...current,
                name: event.target.value,
              }));
            }}
            placeholder="Example: Friendly email"
            required
            value={draft.name}
          />
        </label>
        <p className="instruction-editor-helper">
          Prompter places your text between these instructions.
        </p>
        {validationError && (
          <p className="instruction-editor-validation" id={VALIDATION_ID} role="alert">
            {validationError}
          </p>
        )}
        <label>
          Instruction before text
          <textarea
            aria-describedby={validationError ? VALIDATION_ID : undefined}
            aria-invalid={Boolean(validationError && !draft.beforeText.trim())}
            className="instruction-before-text"
            maxLength={MAX_INSTRUCTION_LENGTH}
            onChange={(event) => {
              setValidationError(null);
              setDraft((current) => ({
                ...current,
                beforeText: event.target.value,
              }));
            }}
            placeholder="Rewrite the text in a friendly and helpful tone…"
            required
            value={draft.beforeText}
          />
        </label>
        <label>
          Instruction after text (optional)
          <textarea
            className="instruction-after-text"
            maxLength={MAX_INSTRUCTION_LENGTH}
            onChange={(event) =>
              setDraft((current) => ({
                ...current,
                afterText: event.target.value,
              }))
            }
            placeholder="Example: Return only the rewritten text."
            value={draft.afterText}
          />
        </label>

        <div className="modal-actions">
          {instructionId !== null && (
            <button
              className="danger-button"
              disabled={!canDelete}
              onClick={() =>
                confirmingDelete
                  ? remove(instructionId)
                  : setConfirmingDelete(true)
              }
              title={
                canDelete ? undefined : "Prompter needs at least one instruction"
              }
              type="button"
            >
              <Icon name="trash" size={16} />
              <span>{confirmingDelete ? "Confirm delete" : "Delete"}</span>
            </button>
          )}
          <span />
          <button
            className="secondary-button"
            onClick={closeDialog}
            type="button"
          >
            Cancel
          </button>
          <button className="primary-button" type="submit">
            Save instruction
          </button>
        </div>
      </form>
    </ModalBackdrop>
  );
}
