import { createSignal, For, Match, onSettled, Show, Switch } from "solid-js";
import { api, type Lang, type QuestionKind, type QuizState } from "../api";
import { WordText } from "../components/Grammar";
import Icon from "../components/Icon";
import { Confetti, LangPill, Spinner, toast } from "../components/ui";
import { DEGREE_NAME, LANG_NAME, TENSE_NAME } from "../lib";

type Feedback = { choice: number; answer: number; correct: boolean; next: QuizState };

const KEYS = ["A", "B", "C", "D", "E"];

const PRAISE_GOOD = ["Správně!", "Přesně tak!", "Paráda!", "Jde ti to!", "Bingo!"];
const PRAISE_BAD = ["Tohle ne.", "Vedle.", "Skoro…", "Příště!"];
const pick = (xs: string[]) => xs[Math.floor(Math.random() * xs.length)];

/** The languages a question goes between, or for a grammar question its language and topic. */
function direction(k: QuestionKind, learning: Lang): { from: Lang | "cs"; to: Lang | "cs" } | { lang: Lang; topic: string } {
  switch (k.kind) {
    case "to_target":
      return { from: "cs", to: learning };
    case "to_cs":
      return { from: learning, to: "cs" };
    case "article":
      return { lang: learning, topic: "rod" };
    case "conjugation":
      return { lang: learning, topic: "časování" };
    case "comparison":
      return { lang: learning, topic: "stupňování" };
    case "agreement":
      return { lang: learning, topic: "shoda" };
    case "case":
      return { lang: learning, topic: "pád" };
    case "word_order":
      return { lang: learning, topic: "slovosled" };
  }
}

/** The language a question's prompt is written in. */
function promptLang(k: QuestionKind, learning: Lang): Lang | "cs" {
  const d = direction(k, learning);
  return "topic" in d ? d.lang : d.from;
}

/** The tense or degree a question asks for, shown next to the prompt in the review. */
function detail(k: QuestionKind): string | null {
  if (k.kind === "conjugation") return TENSE_NAME[k.tense];
  if (k.kind === "comparison") return DEGREE_NAME[k.degree];
  return null;
}

function ask(k: QuestionKind) {
  switch (k.kind) {
    case "to_target":
    case "to_cs":
      return "Vyber správný překlad";
    case "article":
      return "Vyber správný člen";
    case "conjugation":
      return `Doplň správný tvar · ${TENSE_NAME[k.tense]}`;
    case "comparison":
      return `Vyber ${DEGREE_NAME[k.degree]}`;
    case "agreement":
      return "Doplň tvar, který se shoduje";
    case "case":
      return "S jakým pádem se pojí?";
    case "word_order":
      return "Vyber větu se správným slovosledem";
  }
}

function verdict(score: number, total: number) {
  const r = total ? score / total : 0;
  if (r === 1) return { title: "Perfektní!", sub: "Ani jedna chyba. Klobouk dolů." };
  if (r >= 0.8) return { title: "Skvělá práce!", sub: "Skoro všechno sedí." };
  if (r >= 0.5) return { title: "Dobrý základ", sub: "Zbytek dotáhneš zítra." };
  return { title: "Zítra to bude lepší", sub: "Mrkni na odpovědi, ať si je zapamatuješ." };
}

export default function Quiz() {
  const [quiz, setQuiz] = createSignal<QuizState>(() => api.quiz());
  const [feedback, setFeedback] = createSignal<Feedback | null>(null);
  const [praise, setPraise] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const [justFinished, setJustFinished] = createSignal(false);

  const start = async () => {
    setBusy(true);
    try {
      setQuiz(await api.startQuiz());
    } catch (e) {
      toast((e as Error).message, "error");
    } finally {
      setBusy(false);
    }
  };

  const choose = async (choice: number) => {
    if (busy() || feedback() || quiz().status !== "in_progress") return;
    setBusy(true);
    try {
      const r = await api.answer(quiz().attempt_id, quiz().index, choice);
      setPraise(pick(r.correct ? PRAISE_GOOD : PRAISE_BAD));
      setFeedback({ choice, answer: r.answer, correct: r.correct, next: r.state });
      navigator.vibrate?.(r.correct ? 15 : [30, 40, 30]);
    } catch (e) {
      toast((e as Error).message, "error");
    } finally {
      setBusy(false);
    }
  };

  const next = () => {
    const f = feedback();
    if (!f) return;
    if (f.next.status === "done") setJustFinished(true);
    setQuiz(f.next);
    setFeedback(null);
  };

  onSettled(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      if (feedback() && (e.key === "Enter" || e.key === " ")) {
        e.preventDefault();
        next();
        return;
      }
      const k = e.key.toUpperCase();
      const idx = KEYS.indexOf(k) >= 0 ? KEYS.indexOf(k) : Number(e.key) - 1;
      if (idx >= 0 && idx < (quiz().question?.options.length ?? 0)) choose(idx);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const optionClass = (i: number) => {
    const f = feedback();
    if (!f) return "option";
    return ["option", { correct: i === f.answer, wrong: i === f.choice && !f.correct, dim: i !== f.answer && i !== f.choice }];
  };

  /** One bar per question: answered ones show right/wrong, the current one pulses. */
  const steps = () => {
    const q = quiz();
    const results = feedback() ? feedback()!.next.results : q.results;
    return Array.from({ length: q.total }, (_, i) =>
      i < results.length ? (results[i] ? "ok" : "ko") : i === q.index && !feedback() ? "now" : "",
    );
  };

  return (
    <Switch>
      <Match when={quiz().status === "empty"}>
        <div class="empty-cta">
          <div class="bubble">
            <Icon name="bolt" size={28} />
          </div>
          <p class="cta-title display" style={{ color: "var(--ink)" }}>
            Kvíz zatím nemá z čeho
          </p>
          <p class="muted">Začne, až přidáte první slovo.</p>
          <a class="btn btn-accent" href="/slova/nove">
            <Icon name="plus" />
            Přidat slovo
          </a>
        </div>
      </Match>

      <Match when={quiz().status === "ready"}>
        <div class="cta-card" style={{ "min-height": "300px", "justify-content": "flex-end" }}>
          <span class="cta-icon">
            <Icon name="bolt" size={180} stroke={1.5} />
          </span>
          <p class="eyebrow" style={{ color: "rgb(255 255 255 / 0.8)" }}>
            Dnešní kvíz
          </p>
          <p class="cta-title" style={{ "font-size": "2rem" }}>
            Čeština ↔ {LANG_NAME[quiz().learning]}
          </p>
          <p class="cta-sub">
            Až 10 otázek na překlad, rod a tvary sloves. Počítá se jen první pokus, tak se soustřeď.
          </p>
          <button class="btn btn-lg" onClick={start} disabled={busy()}>
            <Show when={busy()} fallback={<Icon name="bolt" />}>
              <Spinner />
            </Show>
            Začít
          </button>
        </div>
      </Match>

      <Match when={quiz().status === "in_progress" && quiz().question}>
        {(q) => (
          <div class="quiz">
            <div class="quiz-top">
              <a class="icon-btn" href="/" aria-label="Přerušit kvíz">
                <Icon name="x" />
              </a>
              <div class="steps" aria-label={`Otázka ${quiz().index + 1} z ${quiz().total}`}>
                <For each={steps()}>{(s) => <span class={s} />}</For>
              </div>
              <span class="quiz-score">{feedback() ? feedback()!.next.score : quiz().score}</span>
            </div>

            <div class="prompt-card">
              <div class="prompt-dir">
                {(() => {
                  const d = direction(q(), quiz().learning);
                  return "topic" in d ? (
                    <>
                      <LangPill lang={d.lang}>{d.lang}</LangPill>
                      <span>{d.topic}</span>
                    </>
                  ) : (
                    <>
                      <LangPill lang={d.from}>{d.from}</LangPill>
                      <Icon name="arrow" size={16} />
                      <LangPill lang={d.to}>{d.to}</LangPill>
                    </>
                  );
                })()}
              </div>
              <h1 class="prompt-word">
                <WordText lang={promptLang(q(), quiz().learning)} text={q().prompt} />
              </h1>
              <p class="prompt-ask">{ask(q())}</p>
            </div>

            <div class="options">
              <For each={q().options}>
                {(opt, i) => (
                  <button class={optionClass(i())} onClick={() => choose(i())} disabled={!!feedback()}>
                    <span class="key">{KEYS[i()]}</span>
                    {opt}
                  </button>
                )}
              </For>
            </div>
            <p class="kbd-hint">Klávesy A–E nebo 1–5, Enter pro další</p>

            <Show when={feedback()}>
              {(f) => (
                <div class={["feedback", f().correct ? "good" : "bad"]}>
                  <p class="feedback-title">
                    <Icon name={f().correct ? "check" : "x"} size={26} stroke={3} />
                    {praise()}
                  </p>
                  <Show when={!f().correct}>
                    <p class="feedback-answer">
                      Správně je: <strong>{q().options[f().answer]}</strong>
                    </p>
                  </Show>
                  <button class="btn btn-lg btn-wide" onClick={next} autofocus>
                    {f().next.status === "done" ? "Ukázat výsledek" : "Pokračovat"}
                  </button>
                </div>
              )}
            </Show>
          </div>
        )}
      </Match>

      <Match when={quiz().status === "done"}>
        <Show when={justFinished() && quiz().score / Math.max(1, quiz().total) >= 0.7}>
          <Confetti />
        </Show>
        <div class="card result">
          <ScoreRing score={quiz().score} total={quiz().total} />
          <p class="result-title">{verdict(quiz().score, quiz().total).title}</p>
          <p class="muted">{verdict(quiz().score, quiz().total).sub}</p>
          <For each={quiz().partners}>
            {(p) => (
              <p class="person-status">
                <LangPill lang={p.learning} size="sm">
                  {p.name}
                </LangPill>{" "}
                {p.finished ? `má dnes ${p.score} z ${p.total}` : "ještě nedohrál(a)"}
              </p>
            )}
          </For>
        </div>
        <h2 class="section-title">Odpovědi</h2>
        <ul class="review">
          <For each={quiz().review}>
            {(r) => (
              <li class={r.choice === r.answer ? "ok" : "ko"}>
                <a href={`/slova/${r.word_id}`}>
                  <span class="mark">
                    <Icon name={r.choice === r.answer ? "check" : "x"} size={16} stroke={3} />
                  </span>
                  <span class="review-text">
                    <span class="review-prompt">
                      {r.prompt}
                      <Show when={detail(r)}>{(t) => <span class="muted"> · {t()}</span>}</Show>
                    </span>
                    <span class="review-answer">{r.options[r.answer]}</span>
                    <Show when={r.choice !== null && r.choice !== r.answer}>
                      <span class="review-choice">{r.options[r.choice!]}</span>
                    </Show>
                  </span>
                </a>
              </li>
            )}
          </For>
        </ul>
        <p class="muted center">Další kvíz zítra.</p>
      </Match>
    </Switch>
  );
}

function ScoreRing(props: { score: number; total: number }) {
  const R = 70;
  const C = 2 * Math.PI * R;
  const [shown, setShown] = createSignal(0);
  // Animate from empty on first paint.
  onSettled(() => {
    const t = setTimeout(() => setShown(props.total ? props.score / props.total : 0), 60);
    return () => clearTimeout(t);
  });
  return (
    <div class="ring">
      <svg width="168" height="168" viewBox="0 0 168 168" aria-hidden="true">
        <circle class="track" cx="84" cy="84" r={R} fill="none" stroke-width="14" />
        <circle
          class="bar"
          cx="84"
          cy="84"
          r={R}
          fill="none"
          stroke-width="14"
          stroke-linecap="round"
          stroke-dasharray={`${C}`}
          stroke-dashoffset={`${C * (1 - shown())}`}
        />
      </svg>
      <div class="ring-label">
        <span class="ring-score">{props.score}</span>
        <span class="ring-total">z {props.total}</span>
      </div>
    </div>
  );
}
