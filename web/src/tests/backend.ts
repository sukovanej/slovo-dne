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

const routes: Record<string, unknown> = {
  "GET /api/me": me,
  "GET /api/today": { date: today, word },
  "GET /api/words": [word],
  "GET /api/words/1": detail,
  "GET /api/quiz": quiz,
  "GET /api/stats": stats,
};

/**
 * Answers the app's API calls with canned data, signed in as Alice unless `signedIn` is false.
 * Returns the requests nothing answered, so a test can fail on a call it didn't expect.
 */
export function fakeBackend({ signedIn = true } = {}): string[] {
  const unanswered: string[] = [];
  vi.stubGlobal("fetch", async (path: string, init?: RequestInit) => {
    const key = `${init?.method ?? "GET"} ${path}`;
    if (!signedIn) return Response.json({ error: "Nepřihlášen" }, { status: 401 });
    if (key in routes) return Response.json(routes[key]);
    unanswered.push(key);
    return Response.json({ error: "Nenalezeno" }, { status: 404 });
  });
  return unanswered;
}
