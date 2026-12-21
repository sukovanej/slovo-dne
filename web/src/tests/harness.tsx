import { captureArtifact } from "@solidjs/diagnostics";
import { render } from "@solidjs/web";
import { flush } from "solid-js";
import { afterEach, expect, vi } from "vitest";
import App from "../App";
import { fakeBackend } from "./backend";

let dispose: (() => void) | undefined;

afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.innerHTML = "";
});

export interface Page {
  root: HTMLElement;
  /** Waits until no skeleton is left and `text` is on the page. */
  see(text: string): Promise<void>;
  /** The button with this text or aria-label, else the first whose text contains it. */
  button(label: string): HTMLButtonElement;
  /** Clicks a button and applies the writes it made, like a click a user sees the result of. */
  click(label: string): void;
  /** The input or textarea with this placeholder. */
  field(placeholder: string): HTMLInputElement | HTMLTextAreaElement;
  /** Sets a field's value the way typing does, firing `input`, and applies the writes. */
  type(el: HTMLInputElement | HTMLTextAreaElement, value: string): void;
}

function page(root: HTMLElement): Page {
  return {
    root,
    see: (text) =>
      vi.waitFor(() => {
        expect(root.querySelector(".splash, .skeleton")).toBeNull();
        expect(root.textContent).toContain(text);
      }),
    button(label) {
      const all = [...root.querySelectorAll("button")];
      const found =
        all.find((b) => b.textContent?.trim() === label || b.getAttribute("aria-label") === label) ??
        all.find((b) => b.textContent?.includes(label));
      if (!found) throw new Error(`No button "${label}"`);
      return found;
    },
    click(label) {
      this.button(label).click();
      flush();
    },
    field(placeholder) {
      const found = root.querySelector<HTMLInputElement | HTMLTextAreaElement>(`[placeholder="${placeholder}"]`);
      if (!found) throw new Error(`No field with placeholder "${placeholder}"`);
      return found;
    },
    type(el, value) {
      el.value = value;
      el.dispatchEvent(new Event("input", { bubbles: true }));
      flush();
    },
  };
}

/**
 * Renders the app at `path`, then runs `steps` against it, all inside one diagnostics capture.
 * Fails when the page calls an API route the fake backend doesn't answer.
 */
export async function visit(
  path: string,
  steps: (page: Page) => Promise<void>,
  backend: Parameters<typeof fakeBackend>[0] = {},
) {
  history.replaceState(null, "", path);
  const { calls, unanswered } = fakeBackend(backend);
  const root = document.body.appendChild(document.createElement("div"));
  const { artifact } = await captureArtifact(
    async () => {
      dispose = render(() => <App />, root);
      await steps(page(root));
    },
    { scenario: path },
  );
  expect(unanswered).toEqual([]);
  return { artifact, calls };
}
