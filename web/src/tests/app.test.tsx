import { describe, expect, it } from "vitest";
import { sample } from "./backend";
import { visit } from "./harness";
import { TIMING_CODES as allow } from "./timing";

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
    const { artifact } = await visit(path, (page) => page.see(text));
    expect(artifact).toHaveNoDiagnostics({ allow });
  });

  it("login screen", async () => {
    const { artifact } = await visit("/", (page) => page.see("Přihlásit přes Google"), { signedIn: false });
    expect(artifact).toHaveNoDiagnostics({ allow });
  });
});

describe("app shell", () => {
  it("shows a failed sign-in check and asks again on retry", async () => {
    let fail = true;
    const { artifact, calls } = await visit(
      "/",
      async (page) => {
        await page.see("Server spadl");
        fail = false;
        page.click("Zkusit znovu");
        await page.see("Dnešní slovo");
      },
      {
        overrides: {
          "GET /api/me": () =>
            fail ? Response.json({ error: "Server spadl" }, { status: 500 }) : sample.me,
        },
      },
    );
    expect(calls.filter((c) => c.key === "GET /api/me")).toHaveLength(2);
    expect(artifact).toHaveNoDiagnostics({ allow });
  });
});
