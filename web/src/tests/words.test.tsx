import { describe, expect, it } from "vitest";
import type { WordSummary } from "../api";
import { addDays } from "../lib";
import { sample } from "./backend";
import { visit } from "./harness";
import { TIMING_CODES as allow } from "./timing";

/** Four words on the four days up to today, so the search box shows. */
const words: WordSummary[] = [
  sample.word,
  { ...sample.word, id: 2, date: addDays(sample.word.date, -1), cs: "kočka", es: { word: "gato", article: "el", gender: "masculine" } },
  { ...sample.word, id: 3, date: addDays(sample.word.date, -2), cs: "dům", es: { word: "casa", article: "la", gender: "feminine" } },
  { ...sample.word, id: 4, date: addDays(sample.word.date, -3), cs: "stůl", es: { word: "mesa", article: "la", gender: "feminine" } },
];

describe("words", () => {
  it("filters as you type and keeps the cards when the search is cleared", async () => {
    const { artifact } = await visit(
      "/slova",
      async (page) => {
        await page.see("4 slova");
        const search = page.field("Hledat česky, německy nebo španělsky");
        const card = page.root.querySelector('a[href="/slova/2"]');

        page.type(search, "gat");
        await page.see("gato");
        expect(page.root.querySelectorAll(".word-card")).toHaveLength(1);

        page.type(search, "");
        await page.see("casa");
        expect(page.root.querySelectorAll(".word-card")).toHaveLength(4);
        // The same word keeps its card instead of being rebuilt.
        expect(page.root.querySelector('a[href="/slova/2"]')).toBe(card);
      },
      { overrides: { "GET /api/words": words } },
    );
    expect(artifact).toHaveNoDiagnostics({ allow });
  });
});
