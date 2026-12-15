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

export const CATEGORIES = [
  "noun",
  "verb",
  "adjective",
  "adverb",
  "pronoun",
  "numeral",
  "preposition",
  "conjunction",
  "particle",
  "interjection",
  "phrase",
] as const;
export type Category = (typeof CATEGORIES)[number];

/** "plural" marks nouns used only in the plural ("die Leute"). */
export type GermanGender = "masculine" | "feminine" | "neuter" | "plural";
/**
 * "feminine_with_el": feminine, but "el" in the singular ("el agua"). The plural ones are
 * nouns used only in the plural ("los víveres", "las gafas").
 */
export type SpanishGender = "masculine" | "feminine" | "feminine_with_el" | "masculine_plural" | "feminine_plural";
export type Gender = GermanGender | SpanishGender;

export const PERSONS = [
  "first_singular",
  "second_singular",
  "third_singular",
  "first_plural",
  "second_plural",
  "third_plural",
] as const;
export type Person = (typeof PERSONS)[number];

/** One form per person, without the subject pronoun. */
export type Forms = Record<Person, string>;

export type Tense = "present" | "past" | "perfect";

/** A verb always has its present; the other tenses are missing when the AI got them wrong. */
export interface Conjugation {
  present: Forms;
  /** German Präteritum, Spanish pretérito indefinido. */
  past?: Forms;
  /** German Perfekt, Spanish pretérito perfecto, with the auxiliary: "bin gegangen", "he ido". */
  perfect?: Forms;
}

/** German comparison; the word itself is the positive ("müde"). */
export interface Comparison {
  comparative: string;
  /** With "am": "am müdesten". */
  superlative: string;
}

/** Spanish adjective forms; the word itself is the masculine singular. */
export interface Agreement {
  masculine_singular: string;
  feminine_singular: string;
  masculine_plural: string;
  feminine_plural: string;
}

/** The case a German preposition takes. */
export type GermanCase = "accusative" | "dative" | "genitive" | "accusative_or_dative";

/** The word order after a German conjunction: "und ich bin müde" or "weil ich müde bin". */
export type WordOrder = "unchanged" | "verb_last";

export type Degree = "comparative" | "superlative";

/** The word class together with its grammar, so the two can't disagree. */
export type Grammar =
  | { noun: { de?: GermanGender; es?: SpanishGender } }
  | { verb: { de?: Conjugation; es?: Conjugation } }
  | { adjective: { de?: Comparison; es?: Agreement } }
  | { preposition: { de?: GermanCase } }
  | { conjunction: { de?: WordOrder } }
  | "adverb"
  | "pronoun"
  | "numeral"
  | "particle"
  | "interjection"
  | "phrase";

/**
 * A word with a noun's article apart, so pages can set it off. Nouns used without an article
 * and other words have only `word`, as typed.
 */
export type Term<G extends Gender = Gender> =
  | { word: string; article?: undefined; gender?: undefined }
  | { word: string; article: string; gender: G };

export interface WordSummary {
  id: number;
  date: string;
  cs: string;
  de: Term<GermanGender>;
  es: Term<SpanishGender>;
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
  /** null until the word is classified. */
  grammar: Grammar | null;
  examples_de: Example[];
  examples_es: Example[];
  examples_status: JobStatus;
  /** Why the examples failed, in Czech ("Gemini: přetížené (503)"); null unless they failed. */
  examples_error: string | null;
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
  category: Category;
}

/**
 * What a question asks: a translation into the learned language or into Czech, or a grammar
 * question: the article of a German noun, a verb form in one tense, a degree of a German
 * adjective, the Spanish adjective form that agrees, the case a German preposition takes or the
 * word order after a German conjunction.
 */
export type QuestionKind =
  | { kind: "to_target" }
  | { kind: "to_cs" }
  | { kind: "article" }
  | { kind: "conjugation"; tense: Tense }
  | { kind: "comparison"; degree: Degree }
  | { kind: "agreement" }
  | { kind: "case" }
  | { kind: "word_order" };

export interface QuizState {
  attempt_id: number | null;
  date: string;
  status: "empty" | "ready" | "in_progress" | "done";
  learning: Lang;
  index: number;
  total: number;
  score: number;
  results: boolean[];
  question: (QuestionKind & { prompt: string; options: string[] }) | null;
  review: (QuestionKind & {
    word_id: number;
    prompt: string;
    options: string[];
    answer: number;
    choice: number | null;
  })[];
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
    hardest: {
      word_id: number;
      cs: string;
      de: Term<GermanGender>;
      es: Term<SpanishGender>;
      misses: number;
      attempts: number;
    }[];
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
  createWord: (w: {
    date: string;
    cs: string;
    de: string;
    es: string;
    image_prompt?: string;
    /** Only a class the person clicked; omit to let the AI decide. */
    category?: Category;
  }) =>
    request<WordDetail>("POST", "/api/words", w),
  updateWord: (
    id: number,
    w: {
      date: string;
      cs: string;
      de: string;
      es: string;
      /** Only a class the person clicked. Omitted, the server keeps the class while the word
       * stays the same and lets the AI decide it again when the word changes. */
      category?: Category;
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
