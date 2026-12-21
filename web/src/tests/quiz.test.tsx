import { describe, expect, it, vi } from "vitest";
import { visit } from "./harness";
import { TIMING_CODES as allow } from "./timing";

describe("quiz", () => {
  it("plays from start to the result without Solid diagnostics", async () => {
    const { artifact, calls } = await visit("/kviz", async (page) => {
      await page.see("Dnešní kvíz");
      page.click("Začít");
      await page.see("Vyber správný překlad");

      page.click("perro");
      await page.see("Pokračovat");
      page.click("Pokračovat");
      await vi.waitFor(() => expect(page.root.querySelector('[aria-label="Otázka 2 z 2"]')).not.toBeNull());

      // The keyboard answers too: A picks the first option, Enter moves on.
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "a" }));
      await page.see("Ukázat výsledek");
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
      await page.see("Perfektní!");
    });
    expect(calls.filter((c) => c.key === "POST /api/quiz/answer").map((c) => c.body)).toEqual([
      { attempt_id: 7, index: 0, choice: 0 },
      { attempt_id: 7, index: 1, choice: 0 },
    ]);
    expect(artifact).toHaveNoDiagnostics({ allow });
  });
});
