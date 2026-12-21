import { captureArtifact } from "@solidjs/diagnostics";
import { render } from "@solidjs/web";
import { afterEach, describe, expect, it, vi } from "vitest";
import App from "../App";
import { fakeBackend } from "./backend";
import { TIMING_CODES as allow } from "./timing";

let dispose: (() => void) | undefined;

afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.innerHTML = "";
});

/** Renders the app at `path` and waits until no skeleton is left and `text` is on the page. */
async function open(path: string, text: string, { signedIn = true } = {}) {
  history.replaceState(null, "", path);
  const unanswered = fakeBackend({ signedIn });
  const root = document.body.appendChild(document.createElement("div"));
  const { artifact } = await captureArtifact(
    async () => {
      dispose = render(() => <App />, root);
      await vi.waitFor(() => {
        expect(root.querySelector(".splash, .skeleton")).toBeNull();
        expect(root.textContent).toContain(text);
      });
    },
    { scenario: path },
  );
  expect(unanswered).toEqual([]);
  return artifact;
}

describe("every page renders without Solid diagnostics", () => {
  it.each([
    ["/", "Dnešní slovo"],
    ["/slova", "perro"],
    ["/slova/nove", "Co se naučíte?"],
    ["/slova/1", "El perro ladra."],
    ["/kviz", "Dnešní kvíz"],
    ["/statistiky", "Posledních 14 dní"],
    ["/neexistuje", "Dnešní slovo"],
  ])("%s", async (path, text) => {
    expect(await open(path, text)).toHaveNoDiagnostics({ allow });
  });

  it("login screen", async () => {
    const artifact = await open("/", "Přihlásit přes Google", { signedIn: false });
    expect(artifact).toHaveNoDiagnostics({ allow });
  });
});
