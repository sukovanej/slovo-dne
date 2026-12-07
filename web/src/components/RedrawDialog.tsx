import { createSignal, onSettled } from "solid-js";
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
  const [prompt, setPrompt] = createSignal(props.prompt);
  const [instructions, setInstructions] = createSignal(props.instructions);

  onSettled(() => {
    dialog?.showModal();
    instructionsInput?.focus();
    return () => dialog?.close();
  });

  const submit = (e: Event) => {
    e.preventDefault();
    props.onClose({ prompt: prompt(), instructions: instructions() });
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
            rows={2}
            value={instructions()}
            onInput={(e) => setInstructions(e.currentTarget.value)}
            placeholder="např. v zimě, bez lidí, víc barev"
          />
          <span class="field-hint">Nepovinné. Mají přednost před výchozím stylem.</span>
        </label>
        <label class="field">
          <span class="field-label">Co nakreslit</span>
          <textarea
            rows={3}
            value={prompt()}
            onInput={(e) => setPrompt(e.currentTarget.value)}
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
