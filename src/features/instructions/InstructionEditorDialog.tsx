import { useState, type FormEvent } from "react";
import { closeDialog } from "../../shared/dialog";
import { Icon } from "../../shared/Icon";
import { ModalBackdrop } from "../../shared/ModalBackdrop";
import { useFocusReturn } from "../../shared/useFocusReturn";
import type { InstructionDraft } from "./model";
import { useInstructionStore } from "./store";

const TITLE_ID = "instruction-editor-title";
const VALIDATION_ID = "instruction-editor-validation";
const QUESTION_ID = "instruction-editor-question";
const MAX_NAME_LENGTH = 100;
const MAX_INSTRUCTION_LENGTH = 100_000;

const NEW_DRAFT: InstructionDraft = {
  name: "",
  beforeText: "",
  afterText: "",
  color: "rose",
};

type QuestionProps = {
  text: string;
  confirmLabel: string;
  onConfirm: () => void;
  onKeepEditing: () => void;
};

/** Takes the place of the dialog's buttons until the user has answered. */
function Question({
  text,
  confirmLabel,
  onConfirm,
  onKeepEditing,
}: QuestionProps) {
  useFocusReturn();

  return (
    <div aria-labelledby={QUESTION_ID} className="modal-actions" role="group">
      <p id={QUESTION_ID}>{text}</p>
      <button
        autoFocus
        className="secondary-button"
        onClick={onKeepEditing}
        type="button"
      >
        Keep editing
      </button>
      <button className="danger-button" onClick={onConfirm} type="button">
        {confirmLabel}
      </button>
    </div>
  );
}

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
  const [original] = useState<InstructionDraft>(
    () => instructions.find(({ id }) => id === instructionId) ?? NEW_DRAFT,
  );
  const [draft, setDraft] = useState(original);
  const [question, setQuestion] = useState<"discard" | "delete" | null>(null);
  const [validationError, setValidationError] = useState<string | null>(null);

  const hasChanges =
    draft.name !== original.name ||
    draft.beforeText !== original.beforeText ||
    draft.afterText !== original.afterText;

  function requestClose() {
    if (hasChanges) setQuestion("discard");
    else closeDialog();
  }

  function keepEditing() {
    setQuestion(null);
  }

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
    <ModalBackdrop onClose={question === null ? requestClose : keepEditing}>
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
            onClick={requestClose}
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

        <div className="modal-actions" hidden={question !== null}>
          {instructionId !== null && (
            <button
              className="danger-button"
              disabled={!canDelete}
              onClick={() => setQuestion("delete")}
              title={
                canDelete ? undefined : "Prompter needs at least one instruction"
              }
              type="button"
            >
              <Icon name="trash" size={16} />
              <span>Delete</span>
            </button>
          )}
          <span />
          <button
            className="secondary-button"
            onClick={requestClose}
            type="button"
          >
            Cancel
          </button>
          <button className="primary-button" type="submit">
            Save instruction
          </button>
        </div>
        {question === "discard" && (
          <Question
            confirmLabel="Discard changes"
            onConfirm={closeDialog}
            onKeepEditing={keepEditing}
            text="Discard your changes?"
          />
        )}
        {question === "delete" && instructionId !== null && (
          <Question
            confirmLabel="Confirm delete"
            onConfirm={() => remove(instructionId)}
            onKeepEditing={keepEditing}
            text={`Delete “${original.name}”? This cannot be undone.`}
          />
        )}
      </form>
    </ModalBackdrop>
  );
}
