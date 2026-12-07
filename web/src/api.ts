export type Lang = "de" | "es";

export interface Me {
  id: number;
  email: string;
  name: string;
  picture: string | null;
  learning: Lang;
  partners: { name: string; learning: Lang }[];
  /** YYYY-MM-DD; every day from here to today should have a word. */
  start_date: string | null;
  today: string;
}

export interface WordSummary {
  id: number;
  date: string;
  cs: string;
  de: string;
  es: string;
  image_url: string | null;
  image_status: JobStatus;
}

/** Background generation state. "none" = never requested. */
export type JobStatus = "none" | "pending" | "done" | "failed";

export interface Example {
  text: string;
  cs: string;
}

export interface WordDetail extends WordSummary {
  examples_de: Example[];
  examples_es: Example[];
  examples_status: JobStatus;
  /** What to draw; empty means a scene built from the word itself. */
  image_prompt: string;
  /** The extra wishes the last drawing was asked with. */
  image_instructions: string;
  created_by: string | null;
}

export interface Candidate {
  term: string;
  note: string;
}

export interface Suggestions {
  de: Candidate[];
  es: Candidate[];
  image_prompt: string;
}

export type Direction = "to_target" | "to_cs";

export interface QuizState {
  attempt_id: number | null;
  date: string;
  status: "empty" | "ready" | "in_progress" | "done";
  learning: Lang;
  index: number;
  total: number;
  score: number;
  results: boolean[];
  question: {
    direction: Direction;
    from: Lang | "cs";
    to: Lang | "cs";
    prompt: string;
    options: string[];
  } | null;
  review: {
    word_id: number;
    direction: Direction;
    prompt: string;
    options: string[];
    answer: number;
    choice: number | null;
  }[];
  partners: { name: string; learning: Lang; score: number | null; total: number | null; finished: boolean }[];
}

export interface AnswerResult {
  correct: boolean;
  answer: number;
  state: QuizState;
}

export interface Stats {
  today: string;
  word_count: number;
  users: {
    id: number;
    name: string;
    learning: Lang;
    is_me: boolean;
    days: { date: string; score: number; total: number }[];
    streak: number;
    best_streak: number;
    average: number;
    correct_total: number;
    perfect_days: number;
    hardest: { word_id: number; cs: string; target: string; misses: number; attempts: number }[];
  }[];
}

export class ApiError extends Error {
  constructor(
    public status: number,
    message: string,
  ) {
    super(message);
  }
}

async function request<T>(method: string, path: string, body?: unknown): Promise<T> {
  const res = await send(method, path, body);
  if (res.status === 401 && path !== "/api/me") {
    // The session expired mid-use: reload into the login screen instead of a dead-end error.
    window.location.reload();
    return new Promise<T>(() => {});
  }
  return readJson<T>(res);
}

function send(method: string, path: string, body?: unknown): Promise<Response> {
  return fetch(path, {
    method,
    headers: method === "GET" ? {} : { "Content-Type": "application/json" },
    body: method === "GET" ? undefined : JSON.stringify(body ?? {}),
    credentials: "same-origin",
  });
}

async function readJson<T>(res: Response): Promise<T> {
  if (!res.ok) {
    let message = `Chyba ${res.status}`;
    try {
      const data = await res.json();
      if (data?.error) message = data.error;
    } catch {
      /* not JSON */
    }
    throw new ApiError(res.status, message);
  }
  return res.json() as Promise<T>;
}

export const api = {
  me: () => request<Me>("GET", "/api/me"),
  logout: () => request<{ ok: boolean }>("POST", "/auth/logout"),
  today: () => request<{ date: string; word: WordSummary | null }>("GET", "/api/today"),
  words: () => request<WordSummary[]>("GET", "/api/words"),
  word: (id: number) => request<WordDetail>("GET", `/api/words/${id}`),
  suggest: (cs: string, hint: string) => request<Suggestions>("POST", "/api/suggest", { cs, hint }),
  createWord: (w: { date: string; cs: string; de: string; es: string; image_prompt?: string }) =>
    request<WordDetail>("POST", "/api/words", w),
  updateWord: (
    id: number,
    w: {
      date: string;
      cs: string;
      de: string;
      es: string;
      /** Omit to leave the stored sentences untouched. */
      examples_de?: Example[];
      examples_es?: Example[];
    },
  ) => request<WordDetail>("PUT", `/api/words/${id}`, w),
  deleteWord: (id: number) => request<{ ok: boolean }>("DELETE", `/api/words/${id}`),
  regenerate: (id: number) => request<WordDetail>("POST", `/api/words/${id}/regenerate`),
  nextImage: (id: number, opts: { prompt?: string; instructions?: string } = {}) =>
    request<WordDetail>("POST", `/api/words/${id}/image/next`, opts),
  quiz: () => request<QuizState>("GET", "/api/quiz"),
  startQuiz: () => request<QuizState>("POST", "/api/quiz/start"),
  answer: (attemptId: number | null, index: number, choice: number) =>
    request<AnswerResult>("POST", "/api/quiz/answer", { attempt_id: attemptId, index, choice }),
  stats: () => request<Stats>("GET", "/api/stats"),
};
