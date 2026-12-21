import { onSettled } from "solid-js";
import Icon from "./Icon";

export interface RedrawRequest {
  prompt: string;
  instructions: string;
}

/**
 * Asks what to draw before a new picture: the stored brief, editable, and one-off extra wishes.
 * Mount it only while open; it opens itself and calls onClose with the request, or null on cancel.
 */
export default function RedrawDialog(props: {
  prompt: string;
  instructions: string;
  onClose: (req: RedrawRequest | null) => void;
}) {
  let dialog: HTMLDialogElement | undefined;
  let instructionsInput: HTMLTextAreaElement | undefined;

  onSettled(() => {
    dialog?.showModal();
    instructionsInput?.focus();
    return () => dialog?.close();
  });

  // The fields start from the stored brief and keep what was typed: a poll that brings a new
  // copy of the word while the dialog is open doesn't overwrite them.
  const submit = (e: SubmitEvent & { currentTarget: HTMLFormElement }) => {
    e.preventDefault();
    const form = new FormData(e.currentTarget);
    props.onClose({ prompt: String(form.get("prompt")), instructions: String(form.get("instructions")) });
  };

  return (
    <dialog
      ref={(el) => (dialog = el)}
      class="dialog"
      onCancel={(e) => {
        e.preventDefault();
        props.onClose(null);
      }}
      onClick={(e) => {
        // A click on the backdrop lands on the <dialog> element itself.
        if (e.target === e.currentTarget) props.onClose(null);
      }}
    >
      <form class="dialog-body" onSubmit={submit}>
        <div class="dialog-icon">
          <Icon name="image" size={24} />
        </div>
        <h2 class="dialog-title">Nový obrázek</h2>
        <label class="field">
          <span class="field-label">Pokyny</span>
          <textarea
            ref={(el) => (instructionsInput = el)}
            name="instructions"
            rows={2}
            defaultValue={props.instructions}
            placeholder="např. v zimě, bez lidí, víc barev"
          />
          <span class="field-hint">Nepovinné. Mají přednost před výchozím stylem.</span>
        </label>
        <label class="field">
          <span class="field-label">Co nakreslit</span>
          <textarea
            name="prompt"
            rows={3}
            defaultValue={props.prompt}
            placeholder="Prázdné = scéna podle slova"
          />
        </label>
        <div class="dialog-actions">
          <button type="button" class="btn btn-ghost" onClick={() => props.onClose(null)}>
            Zrušit
          </button>
          <button type="submit" class="btn btn-primary">
            <Icon name="sparkles" />
            Nakreslit
          </button>
        </div>
      </form>
    </dialog>
  );
}
