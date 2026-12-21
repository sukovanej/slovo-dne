import { vi } from "vitest";
import type { Me, QuizState, Stats, WordDetail, WordSummary } from "../api";
import { todayIso } from "../lib";

const today = todayIso();

const word: WordSummary = {
  id: 1,
  date: today,
  cs: "pes",
  de: { word: "Hund", article: "der", gender: "masculine" },
  es: { word: "perro", article: "el", gender: "masculine" },
  image_url: null,
  image_status: "none",
};

const detail: WordDetail = {
  ...word,
  grammar: { noun: { de: "masculine", es: "masculine" } },
  examples_de: [{ text: "Der Hund bellt.", cs: "Pes štěká." }],
  examples_es: [{ text: "El perro ladra.", cs: "Pes štěká." }],
  examples_status: "done",
  examples_error: null,
  image_prompt: "",
  image_instructions: "",
  created_by: "Alice",
};

const me: Me = {
  id: 1,
  email: "alice@example.com",
  name: "Alice",
  picture: null,
  learning: "es",
  partners: [{ name: "Bob", learning: "de" }],
  start_date: today,
  today,
};

const quiz: QuizState = {
  attempt_id: null,
  date: today,
  status: "ready",
  learning: "es",
  index: 0,
  total: 2,
  score: 0,
  results: [],
  question: null,
  review: [],
  partners: [{ name: "Bob", learning: "de", score: null, total: null, finished: false }],
};

const stats: Stats = {
  today,
  word_count: 1,
  users: [
    {
      id: 1,
      name: "Alice",
      learning: "es",
      is_me: true,
      days: [{ date: today, score: 1, total: 2 }],
      streak: 1,
      best_streak: 1,
      average: 0.5,
      correct_total: 1,
      perfect_days: 0,
      hardest: [{ word_id: 1, cs: word.cs, de: word.de, es: word.es, misses: 1, attempts: 1 }],
    },
    {
      id: 2,
      name: "Bob",
      learning: "de",
      is_me: false,
      days: [],
      streak: 0,
      best_streak: 0,
      average: 0,
      correct_total: 0,
      perfect_days: 0,
      hardest: [],
    },
  ],
};

const answer = (correct: boolean, state: QuizState) => ({ correct, answer: 0, state });

const inProgress: QuizState = {
  ...quiz,
  attempt_id: 7,
  status: "in_progress",
  question: { kind: "to_target", prompt: "pes", options: ["perro", "gato", "casa", "mesa", "silla"] },
};

const done: QuizState = {
  ...quiz,
  attempt_id: 7,
  status: "done",
  index: 2,
  score: 2,
  results: [true, true],
  review: [
    { kind: "to_target", word_id: 1, prompt: "pes", options: ["perro", "gato"], answer: 0, choice: 0 },
    { kind: "to_cs", word_id: 1, prompt: "perro", options: ["pes", "kočka"], answer: 0, choice: 0 },
  ],
};

/** A canned answer, or a function of the parsed JSON body for routes that need one. */
type Route = unknown | ((body: any) => unknown);

const routes: Record<string, Route> = {
  "GET /api/me": me,
  "GET /api/today": { date: today, word },
  "GET /api/words": [word],
  "GET /api/words/1": detail,
  "GET /api/quiz": quiz,
  "GET /api/stats": stats,
  "POST /api/quiz/start": inProgress,
  "POST /api/quiz/answer": (b: { index: number }) =>
    b.index === 0
      ? answer(true, { ...inProgress, index: 1, score: 1, results: [true] })
      : answer(true, done),
  "POST /api/suggest": {
    de: [{ term: "der Hund", note: "běžné slovo" }],
    es: [{ term: "el perro", note: "běžné slovo" }],
    image_prompt: "pes na louce",
    category: "noun",
  },
  "POST /api/words": detail,
  "PUT /api/words/1": (b: { cs: string }) => ({ ...detail, cs: b.cs }),
  "POST /api/words/1/image/next": { ...detail, image_status: "pending" },
  "DELETE /api/words/1": { ok: true },
};

export const sample = { word, detail, me, quiz, stats };

export interface Call {
  key: string;
  body: unknown;
}

/**
 * Answers the app's API calls with canned data, signed in as Alice unless `signedIn` is false.
 * `overrides` replaces or adds routes; a Response answers as it is. Returns every call made and
 * the ones nothing answered, so a test can check what was sent and fail on a call it didn't expect.
 */
export function fakeBackend({ signedIn = true, overrides = {} as Record<string, Route> } = {}) {
  const calls: Call[] = [];
  const unanswered: string[] = [];
  const table = { ...routes, ...overrides };
  vi.stubGlobal("fetch", async (path: string, init?: RequestInit) => {
    const key = `${init?.method ?? "GET"} ${path}`;
    const body = typeof init?.body === "string" ? JSON.parse(init.body) : undefined;
    calls.push({ key, body });
    if (!signedIn) return Response.json({ error: "Nepřihlášen" }, { status: 401 });
    if (!(key in table)) {
      unanswered.push(key);
      return Response.json({ error: "Nenalezeno" }, { status: 404 });
    }
    const route = table[key];
    const value = typeof route === "function" ? route(body) : route;
    return value instanceof Response ? value : Response.json(value);
  });
  return { calls, unanswered };
}
