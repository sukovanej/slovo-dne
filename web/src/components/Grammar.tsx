import { createSignal, For, Show } from "solid-js";
import { CATEGORIES, type Category, type Conjugation, type Lang, PERSONS, type Tense, type Term } from "../api";
import { CATEGORY_NAME, GENDER_NAME, PRONOUNS, TENSE_NAME, TENSE_TITLE } from "../lib";
import { LangPill } from "./ui";

/**
 * Text that moves to the next line a whole word at a time. A word too long for a line of its own is
 * hyphenated by the rules of its language: "Weihnachts-gebäck".
 */
export function WordText(props: { lang: Lang | "cs"; text: string }) {
  return (
    <For each={props.text.split(" ")} keyed={false}>
      {(word, i) => (
        <>
          {i > 0 ? " " : ""}
          <span class="whole-word" lang={props.lang}>
            {word()}
          </span>
        </>
      )}
    </For>
  );
}

/** A word with a noun's article set off in the colour of its gender. */
export function TermText(props: { lang: Lang; term: Term }) {
  return (
    <span class="term">
      <Show when={props.term.gender}>
        {(g) => (
          <>
            <span class="term-article" data-gender={g()} title={GENDER_NAME[g()]}>
              {props.term.article}
            </span>{" "}
          </>
        )}
      </Show>
      <WordText lang={props.lang} text={props.term.word} />
    </span>
  );
}

/** The gender as a small tag with a dot in the gender's colour. */
export function GenderTag(props: { term: Term }) {
  return (
    <Show when={props.term.gender}>
      {(g) => (
        <span class="tag gender-tag" data-gender={g()}>
          {GENDER_NAME[g()]}
        </span>
      )}
    </Show>
  );
}

/** Segmented choice of the word class. null means nothing chosen yet. */
export function CategoryPicker(props: { value: Category | null; onChange: (c: Category) => void }) {
  return (
    <div class="category-picker" role="radiogroup" aria-label="Slovní druh">
      <For each={CATEGORIES}>
        {(c) => (
          <button
            type="button"
            role="radio"
            aria-checked={props.value === c ? "true" : "false"}
            onClick={() => props.onChange(c)}
          >
            {CATEGORY_NAME[c]}
          </button>
        )}
      </For>
    </div>
  );
}

type Part = { text: string; hot: boolean };

/**
 * Splits each form into the part shared by all persons and the part that changes, word by word:
 * "geh|e", "geh|st", "freu|e |mich". A word the same in every form ("auf") stays plain; one that
 * shares under two letters with the others ("bin", "ist") is all ending.
 */
export function endings(forms: string[]): Part[][] {
  const words = forms.map((f) => f.split(" "));
  const aligned = words.every((w) => w.length === words[0].length);
  return words.map((ws) =>
    ws.flatMap((word, pos) => {
      const parts: Part[] = pos > 0 ? [{ text: " ", hot: false }] : [];
      const column = words.map((w) => w[pos]);
      if (!aligned || column.every((c) => c === word)) return [...parts, { text: word, hot: false }];
      let n = 0;
      while (column.every((c) => c[n] !== undefined && c[n] === word[n])) n++;
      if (n < 2) n = 0;
      return [...parts, { text: word.slice(0, n), hot: false }, { text: word.slice(n), hot: true }].filter(
        (p) => p.text,
      );
    }),
  );
}

/** One form with its changing part coloured. */
function Parts(props: { parts: Part[] }) {
  return (
    <For each={props.parts} keyed={false}>
      {(p) => (
        <Show when={p().hot} fallback={p().text}>
          <span class="hot">{p().text}</span>
        </Show>
      )}
    </For>
  );
}

const TENSES: Tense[] = ["present", "past", "perfect"];

/** Singular persons on the left, plural on the right; the changing endings are coloured. */
export function ConjugationCard(props: { lang: Lang; verb: string; conjugation: Conjugation; stale?: boolean }) {
  const [picked, setPicked] = createSignal<Tense>("present");
  const tenses = () => TENSES.flatMap((t) => (props.conjugation[t] ? [{ tense: t, forms: props.conjugation[t] }] : []));
  // A new conjugation may lack the tense picked for the old one; the present is always there.
  const active = () => tenses().find((t) => t.tense === picked()) ?? tenses()[0];
  return (
    <section class={["conj", props.lang, { stale: props.stale }]} aria-label={`Časování: ${props.verb}`}>
      <header class="conj-head">
        <div class="conj-title">
          <span class="conj-eyebrow">
            <LangPill lang={props.lang} size="sm">
              {props.lang}
            </LangPill>
            Časování
          </span>
          <span class="conj-verb">
            <WordText lang={props.lang} text={props.verb} />
          </span>
        </div>
        <Show when={tenses().length > 1}>
          <div class="conj-tabs" role="tablist" aria-label="Čas">
            <For each={tenses()}>
              {(t) => (
                <button
                  type="button"
                  role="tab"
                  aria-selected={active().tense === t.tense ? "true" : "false"}
                  title={TENSE_TITLE[props.lang][t.tense]}
                  onClick={() => setPicked(t.tense)}
                >
                  {TENSE_NAME[t.tense]}
                </button>
              )}
            </For>
          </div>
        </Show>
      </header>
      <ol class="conj-grid">
        {/* By position: a new copy of the same forms (a poll, a tense switch) updates the rows in
            place instead of rebuilding them and replaying their entry animation. */}
        <For each={endings(PERSONS.map((p) => active().forms[p]))} keyed={false}>
          {(parts, i) => (
            <li style={{ "animation-delay": `${i * 25}ms` }}>
              <span class="conj-pron">{PRONOUNS[props.lang][PERSONS[i]]}</span>
              <span class="conj-form">
                <Parts parts={parts()} />
              </span>
            </li>
          )}
        </For>
      </ol>
    </section>
  );
}

/**
 * Forms of a word that aren't a conjugation: the degrees of a German adjective in a row, the
 * Spanish genders side by side with the plural below. The changing endings are coloured.
 */
export function FormsCard(props: {
  lang: Lang;
  title: string;
  word: string;
  forms: { label: string; form: string }[];
  stale?: boolean;
}) {
  const columns = () => (props.forms.length === 4 ? 2 : props.forms.length);
  return (
    <section class={["conj", props.lang, { stale: props.stale }]} aria-label={`${props.title}: ${props.word}`}>
      <header class="conj-head">
        <div class="conj-title">
          <span class="conj-eyebrow">
            <LangPill lang={props.lang} size="sm">
              {props.lang}
            </LangPill>
            {props.title}
          </span>
          <span class="conj-verb">
            <WordText lang={props.lang} text={props.word} />
          </span>
        </div>
      </header>
      <ol class="conj-grid forms-grid" style={{ "grid-template-columns": `repeat(${columns()}, 1fr)` }}>
        <For each={endings(props.forms.map((f) => f.form))} keyed={false}>
          {(parts, i) => (
            <li style={{ "animation-delay": `${i * 25}ms` }}>
              <span class="conj-pron">{props.forms[i].label}</span>
              <span class="conj-form">
                <Parts parts={parts()} />
              </span>
            </li>
          )}
        </For>
      </ol>
    </section>
  );
}
