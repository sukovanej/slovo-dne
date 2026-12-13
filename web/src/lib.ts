import { createContext } from "solid-js";
import type {
  Agreement,
  Category,
  Comparison,
  Conjugation,
  Degree,
  Gender,
  GermanCase,
  Grammar,
  Lang,
  Me,
  Person,
  Tense,
  Term,
  WordOrder,
} from "./api";

export const MeContext = createContext<Me>();

export const LANG_NAME: Record<Lang | "cs", string> = {
  cs: "čeština",
  de: "němčina",
  es: "španělština",
};

/** Accusative, for "Učíš se …". */
export const LANG_ACC: Record<Lang, string> = {
  de: "němčinu",
  es: "španělštinu",
};

export const FLAG: Record<Lang | "cs", string> = {
  cs: "🇨🇿",
  de: "🇩🇪",
  es: "🇪🇸",
};

export const other = (l: Lang): Lang => (l === "de" ? "es" : "de");

export const CATEGORY_NAME: Record<Category, string> = {
  noun: "podstatné jméno",
  verb: "sloveso",
  adjective: "přídavné jméno",
  adverb: "příslovce",
  pronoun: "zájmeno",
  numeral: "číslovka",
  preposition: "předložka",
  conjunction: "spojka",
  particle: "částice",
  interjection: "citoslovce",
  phrase: "fráze",
};

export const CASE_NAME: Record<GermanCase, string> = {
  accusative: "4. pád (akuzativ)",
  dative: "3. pád (dativ)",
  genitive: "2. pád (genitiv)",
  accusative_or_dative: "4. nebo 3. pád",
};

export const WORD_ORDER_NAME: Record<WordOrder, string> = {
  unchanged: "slovosled beze změny",
  verb_last: "sloveso na konec",
};

export const DEGREE_NAME: Record<Degree, string> = {
  comparative: "2. stupeň",
  superlative: "3. stupeň",
};

export const GENDER_NAME: Record<Gender, string> = {
  masculine: "mužský rod",
  feminine: "ženský rod",
  neuter: "střední rod",
  plural: "jen množné číslo",
  feminine_with_el: "ženský rod, člen el",
  masculine_plural: "mužský rod, jen množné číslo",
  feminine_plural: "ženský rod, jen množné číslo",
};

export const PRONOUNS: Record<Lang, Record<Person, string>> = {
  de: {
    first_singular: "ich",
    second_singular: "du",
    third_singular: "er/sie/es",
    first_plural: "wir",
    second_plural: "ihr",
    third_plural: "sie/Sie",
  },
  es: {
    first_singular: "yo",
    second_singular: "tú",
    third_singular: "él/ella/usted",
    first_plural: "nosotros",
    second_plural: "vosotros",
    third_plural: "ellos/ustedes",
  },
};

/** "der Tisch": the term as one string, for inputs, search and speech. */
export function termText(t: Term): string {
  return t.article ? `${t.article} ${t.word}` : t.word;
}

export function categoryOf(g: Grammar | null): Category | null {
  if (g === null || typeof g === "string") return g;
  return Object.keys(g)[0] as Category;
}

export function conjugationOf(g: Grammar | null, lang: Lang): Conjugation | undefined {
  return typeof g === "object" && g !== null && "verb" in g ? g.verb[lang] : undefined;
}

/** The forms of an adjective in one language, with what each one is, base form first. */
export function adjectiveForms(g: Grammar | null, lang: Lang, word: string): { label: string; form: string }[] {
  if (typeof g !== "object" || g === null || !("adjective" in g)) return [];
  if (lang === "de") {
    const c: Comparison | undefined = g.adjective.de;
    return c
      ? [
          { label: "1. stupeň", form: word },
          { label: DEGREE_NAME.comparative, form: c.comparative },
          { label: DEGREE_NAME.superlative, form: c.superlative },
        ]
      : [];
  }
  const a: Agreement | undefined = g.adjective.es;
  return a
    ? [
        { label: "mužský rod, j. č.", form: a.masculine_singular },
        { label: "ženský rod, j. č.", form: a.feminine_singular },
        { label: "mužský rod, mn. č.", form: a.masculine_plural },
        { label: "ženský rod, mn. č.", form: a.feminine_plural },
      ]
    : [];
}

/** A German preposition's case or conjunction's word order, as a short tag. */
export function germanUsage(g: Grammar | null): string | null {
  if (typeof g !== "object" || g === null) return null;
  if ("preposition" in g && g.preposition.de) return `+ ${CASE_NAME[g.preposition.de]}`;
  if ("conjunction" in g && g.conjunction.de) return WORD_ORDER_NAME[g.conjunction.de];
  return null;
}

/** Short names for tabs and quiz prompts. */
export const TENSE_NAME: Record<Tense, string> = {
  present: "přítomný čas",
  past: "minulý čas",
  perfect: "perfektum",
};

/** What each tense is called in the language itself, as a tooltip. */
export const TENSE_TITLE: Record<Lang, Record<Tense, string>> = {
  de: { present: "Präsens", past: "Präteritum", perfect: "Perfekt" },
  es: { present: "presente", past: "pretérito indefinido", perfect: "pretérito perfecto" },
};

/** Hour (Prague wall clock) at which a new day starts. Matches DAY_START_HOUR on the server. */
const DAY_START_HOUR = 2;

/** Today in Prague as YYYY-MM-DD. Until 2:00 it is still yesterday. */
export function todayIso(): string {
  const parts = new Intl.DateTimeFormat("en-CA", {
    timeZone: "Europe/Prague",
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    hourCycle: "h23",
  }).formatToParts(new Date());
  const get = (t: string) => parts.find((p) => p.type === t)!.value;
  const date = `${get("year")}-${get("month")}-${get("day")}`;
  return Number(get("hour")) < DAY_START_HOUR ? addDays(date, -1) : date;
}

function parseIso(iso: string): Date {
  const [y, m, d] = iso.split("-").map(Number);
  return new Date(Date.UTC(y, m - 1, d, 12));
}

export function formatDate(iso: string, opts: { weekday?: boolean } = {}): string {
  return new Intl.DateTimeFormat("cs-CZ", {
    day: "numeric",
    month: "long",
    year: iso.slice(0, 4) === todayIso().slice(0, 4) ? undefined : "numeric",
    weekday: opts.weekday ? "long" : undefined,
    timeZone: "UTC",
  }).format(parseIso(iso));
}

export function formatShort(iso: string): string {
  return new Intl.DateTimeFormat("cs-CZ", { day: "numeric", month: "numeric", timeZone: "UTC" }).format(
    parseIso(iso),
  );
}

export function addDays(iso: string, n: number): string {
  const d = parseIso(iso);
  d.setUTCDate(d.getUTCDate() + n);
  return d.toISOString().slice(0, 10);
}

/** Czech plural: 1 slovo, 2-4 slova, 5+ slov. */
export function plural(n: number, one: string, few: string, many: string): string {
  if (n === 1) return one;
  if (n >= 2 && n <= 4) return few;
  return many;
}
