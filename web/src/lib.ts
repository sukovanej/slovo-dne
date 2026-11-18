import { createContext } from "solid-js";
import type { Lang, Me } from "./api";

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

/** Today in Prague as YYYY-MM-DD. */
export function todayIso(): string {
  return new Intl.DateTimeFormat("en-CA", { timeZone: "Europe/Prague" }).format(new Date());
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
