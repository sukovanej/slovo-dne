import { describe, expect, it } from "vitest";
import { addDays, todayIso } from "../lib";
import { visit } from "./harness";
import { TIMING_CODES as allow } from "./timing";

describe("add word", () => {
  it("takes suggestions and saves the word on the day from the link", async () => {
    const yesterday = addDays(todayIso(), -1);
    const { artifact, calls } = await visit(`/slova/nove?date=${yesterday}`, async (page) => {
      await page.see("Co se naučíte?");
      expect(page.root.querySelector<HTMLInputElement>('input[type="date"]')!.value).toBe(yesterday);

      page.type(page.field("snídaně"), "pes");
      page.click("Navrhnout překlady");
      await page.see("běžné slovo");
      const own = page.root.querySelectorAll<HTMLInputElement>('[placeholder="nebo napiš vlastní"]');
      expect([...own].map((i) => i.value)).toEqual(["der Hund", "el perro"]);

      page.click("Uložit slovo");
      await page.see("El perro ladra.");
      expect(location.pathname).toBe("/slova/1");
    });
    expect(calls.find((c) => c.key === "POST /api/words")?.body).toEqual({
      date: yesterday,
      cs: "pes",
      de: "der Hund",
      es: "el perro",
      image_prompt: "pes na louce",
    });
    expect(artifact).toHaveNoDiagnostics({ allow });
  });
});
