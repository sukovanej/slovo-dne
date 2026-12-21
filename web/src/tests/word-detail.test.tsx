import { afterEach, describe, expect, it, vi } from "vitest";
import type { WordDetail } from "../api";
import { sample } from "./backend";
import { visit } from "./harness";
import { TIMING_CODES as allow } from "./timing";

const present = {
  first_singular: "corro",
  second_singular: "corres",
  third_singular: "corre",
  first_plural: "corremos",
  second_plural: "corréis",
  third_plural: "corren",
};

/** A verb whose sentences and picture are still being made. */
const verb: WordDetail = {
  ...sample.detail,
  cs: "běžet",
  de: { word: "laufen" },
  es: { word: "correr" },
  grammar: { verb: { es: { present } } },
  examples_es: [
    { text: "Corro cada día.", cs: "Běhám každý den." },
    { text: "Ella corre rápido.", cs: "Běhá rychle." },
    { text: "Corremos juntos.", cs: "Běháme spolu." },
  ],
  examples_status: "pending",
  image_status: "pending",
};

afterEach(() => {
  vi.useRealTimers();
});

describe("word detail", () => {
  it("polls until the picture is drawn and keeps the table and sentences meanwhile", async () => {
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
    let polls = 0;
    const { artifact } = await visit(
      "/slova/1",
      async (page) => {
        await page.see("corremos");
        const row = page.root.querySelector(".conj-grid li");
        const sentence = page.root.querySelector(".examples li");

        await vi.advanceTimersByTimeAsync(3000);
        await vi.waitFor(() => expect(polls).toBe(2));
        // Still pending: the new copy of the word must not rebuild the table or the sentences.
        expect(page.root.querySelector(".conj-grid li")).toBe(row);
        expect(page.root.querySelector(".examples li")).toBe(sentence);

        await vi.advanceTimersByTimeAsync(3000);
        await page.see("Obrázek je hotový.");
        expect(page.root.querySelector(".conj-grid li")).toBe(row);
      },
      {
        overrides: {
          "GET /api/words/1": () => {
            const n = polls++;
            if (n === 0) return verb; // the page's first load
            return n === 1 ? { ...verb } : { ...verb, examples_status: "done", image_status: "done" };
          },
        },
      },
    );
    expect(artifact).toHaveNoDiagnostics({ allow });
  });

  it("edits the word and its sentences", async () => {
    const { artifact, calls } = await visit("/slova/1", async (page) => {
      await page.see("El perro ladra.");
      page.click("Možnosti");
      page.click("Upravit");
      await page.see("Upravit slovo");

      const inputs = () => [...page.root.querySelectorAll<HTMLInputElement>("input")];
      page.type(inputs().find((i) => i.value === "pes")!, "psík");
      page.click("Přidat větu");
      await page.see("Přidat větu");
      page.type(inputs().find((i) => i.closest(".example-edit") && !i.value)!, "El perrito duerme.");

      page.click("Uložit");
      await page.see("Uloženo.");
      await page.see("psík");
    });
    const put = calls.find((c) => c.key === "PUT /api/words/1");
    expect(put?.body).toMatchObject({
      cs: "psík",
      examples_es: [{ text: "El perro ladra.", cs: "Pes štěká." }, { text: "El perrito duerme.", cs: "" }],
    });
    expect(artifact).toHaveNoDiagnostics({ allow });
  });

  it("asks for a new picture from the stored brief with extra wishes", async () => {
    const { artifact, calls } = await visit(
      "/slova/1",
      async (page) => {
        await page.see("El perro ladra.");
        page.click("Nakreslit obrázek");
        await page.see("Nový obrázek");
        expect(page.field("Prázdné = scéna podle slova").value).toBe("pes na louce");
        page.type(page.field("např. v zimě, bez lidí, víc barev"), "v zimě");
        page.click("Nakreslit");
        await page.see("Kreslím obrázek…");
      },
      { overrides: { "GET /api/words/1": { ...sample.detail, image_prompt: "pes na louce" } } },
    );
    expect(calls.find((c) => c.key === "POST /api/words/1/image/next")?.body).toEqual({
      prompt: "pes na louce",
      instructions: "v zimě",
    });
    expect(artifact).toHaveNoDiagnostics({ allow });
  });

  it("deletes the word after confirming", async () => {
    const { artifact, calls } = await visit("/slova/1", async (page) => {
      await page.see("El perro ladra.");
      page.click("Možnosti");
      page.click("Smazat slovo");
      await page.see("Smazat „pes“?");
      page.click("Smazat");
      await page.see("Slovo smazáno.");
      expect(location.pathname).toBe("/slova");
    });
    expect(calls.some((c) => c.key === "DELETE /api/words/1")).toBe(true);
    expect(artifact).toHaveNoDiagnostics({ allow });
  });
});
