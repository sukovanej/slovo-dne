import { createSignal, createStore, For, Match, onSettled, Show, snapshot, Switch, useContext } from "solid-js";
import { useNavigate, useParams } from "@solidjs/router";
import { api, type Category, type Example, type Lang, type WordDetail as Word } from "../api";
import Cover from "../components/Cover";
import { CategoryPicker, ConjugationCard, FormsCard, GenderTag, TermText, WordText } from "../components/Grammar";
import Icon from "../components/Icon";
import RedrawDialog, { type RedrawRequest } from "../components/RedrawDialog";
import { confirmDialog, LangPill, Menu, Spinner, toast } from "../components/ui";
import {
  CATEGORY_NAME,
  conjugationOf,
  adjectiveForms,
  germanUsage,
  formatDate,
  LANG_NAME,
  MeContext,
  other,
  termText,
  categoryOf,
  todayIso,
} from "../lib";

type Draft = {
  date: string;
  cs: string;
  de: string;
  es: string;
  /** A class the user clicked in this edit; null leaves the class to the server. */
  ownCategory: Category | null;
  examples_de: Example[];
  examples_es: Example[];
};

export default function WordDetail() {
  const me = useContext(MeContext);
  const params = useParams();
  const navigate = useNavigate();
  const [word, setWord] = createSignal<Word>(() => api.word(Number(params.id)));
  const [saving, setSaving] = createSignal(false);
  const [editing, setEditing] = createSignal(false);
  const [redrawing, setRedrawing] = createSignal(false);
  const [draft, setDraft] = createStore<Draft>({
    date: "",
    cs: "",
    de: "",
    es: "",
    ownCategory: null,
    examples_de: [],
    examples_es: [],
  });

  const pending = () => word().examples_status === "pending" || word().image_status === "pending";
  const drawing = () => word().image_status === "pending";
  const writing = () => word().examples_status === "pending";

  // Examples and the picture are generated in the background; poll until both are done.
  onSettled(() => {
    const timer = setInterval(async () => {
      if (!pending() || editing()) return;
      try {
        const before = word();
        const next = await api.word(before.id);
        setWord(next);
        if (before.image_status === "pending" && next.image_status === "done") toast("Obrázek je hotový.", "success");
        if (before.image_status === "pending" && next.image_status === "failed")
          toast("Obrázek se nepovedl. Zkus to znovu.", "error");
        if (before.examples_status === "pending" && next.examples_status === "failed")
          toast(`Příklady se nepovedly${next.examples_error ? ` (${next.examples_error})` : ""}. Zkus to znovu.`, "error");
      } catch {
        /* keep polling */
      }
    }, 3000);
    return () => clearInterval(timer);
  });

  const act = async (fn: () => Promise<Word>) => {
    try {
      setWord(await fn());
    } catch (e) {
      toast((e as Error).message, "error");
    }
  };

  const redraw = () => setRedrawing(true);
  const closeRedraw = (req: RedrawRequest | null) => {
    setRedrawing(false);
    if (req) act(() => api.nextImage(word().id, req));
  };
  const rewrite = () => act(() => api.regenerate(word().id));

  /** The sentences as they were when editing started, to tell whether the user changed them. */
  let examplesAtStart = "";

  const startEdit = () => {
    const w = word();
    examplesAtStart = JSON.stringify([w.examples_de, w.examples_es]);
    setDraft((d) => {
      d.date = w.date;
      d.cs = w.cs;
      d.de = termText(w.de);
      d.es = termText(w.es);
      d.ownCategory = null;
      d.examples_de = w.examples_de.map((e) => ({ ...e }));
      d.examples_es = w.examples_es.map((e) => ({ ...e }));
    });
    setEditing(true);
  };

  const saveEdit = async () => {
    setSaving(true);
    try {
      const d = snapshot(draft);
      const examplesEdited = JSON.stringify([d.examples_de, d.examples_es]) !== examplesAtStart;
      setWord(
        await api.updateWord(word().id, {
          date: d.date,
          cs: d.cs,
          de: d.de,
          es: d.es,
          // Only a class the user clicked counts as chosen.
          ...(d.ownCategory ? { category: d.ownCategory } : {}),
          // Only send sentences the user actually touched; otherwise a job's fresh ones stay.
          ...(examplesEdited ? { examples_de: d.examples_de, examples_es: d.examples_es } : {}),
        }),
      );
      setEditing(false);
      toast("Uloženo.", "success");
    } catch (e) {
      toast((e as Error).message, "error");
    } finally {
      setSaving(false);
    }
  };

  const remove = async () => {
    const ok = await confirmDialog({
      title: `Smazat „${word().cs}“?`,
      message: "Slovo zmizí i se svými větami, obrázkem a výsledky v kvízech. Nejde to vrátit.",
      confirmLabel: "Smazat",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.deleteWord(word().id);
      toast("Slovo smazáno.");
      navigate("/slova", { replace: true });
    } catch (e) {
      toast((e as Error).message, "error");
    }
  };

  const langs = (): Lang[] => [me.learning, other(me.learning)];

  // The learned language's table sits right under the word, the other one below the examples.
  /** The verb's conjugation or the adjective's forms in one language. */
  const forms = (lang: Lang) => {
    const adjective = () => adjectiveForms(word().grammar, lang, word()[lang].word);
    return (
      <>
        <Show when={conjugationOf(word().grammar, lang)}>
          {(c) => <ConjugationCard lang={lang} verb={word()[lang].word} conjugation={c()} stale={writing()} />}
        </Show>
        <Show when={adjective().length > 0}>
          <FormsCard
            lang={lang}
            title={lang === "de" ? "Stupňování" : "Tvary"}
            word={word()[lang].word}
            forms={adjective()}
            stale={writing()}
          />
        </Show>
      </>
    );
  };

  /** A German preposition's case or conjunction's word order, next to the German word. */
  const usage = (lang: Lang) => (
    <Show when={lang === "de" && germanUsage(word().grammar)}>{(u) => <span class="tag">{u()}</span>}</Show>
  );

  const field = (key: "date" | "cs" | "de" | "es") => (e: { currentTarget: { value: string } }) => {
    const v = e.currentTarget.value;
    setDraft((d) => {
      d[key] = v;
    });
  };

  const setExample = (lang: Lang, i: number, key: keyof Example, v: string) =>
    setDraft((d) => {
      d[`examples_${lang}`][i][key] = v;
    });

  return (
    <>
      <div class="word-top">
        <button class="icon-btn" aria-label="Zpět" onClick={() => (editing() ? setEditing(false) : history.back())}>
          <Icon name={editing() ? "x" : "back"} />
        </button>
        <Show when={!editing()}>
          <Menu
            label="Možnosti"
            items={[
              { label: "Upravit", icon: "pencil", onSelect: startEdit },
              { label: "Nový obrázek", icon: "image", onSelect: redraw, disabled: drawing() },
              { label: "Nové věty a tvary", icon: "refresh", onSelect: rewrite, disabled: writing() },
              { label: "Smazat slovo", icon: "trash", onSelect: remove, danger: true },
            ]}
          />
        </Show>
      </div>

      <Show
        when={!editing()}
        fallback={
          <div class="card form">
            <h1 class="page-title">Upravit slovo</h1>
            <label class="field">
              <span class="field-label">
                <Icon name="calendar" size={16} />
                Den
              </span>
              <input type="date" value={draft.date} max={todayIso()} onInput={field("date")} />
            </label>
            <For each={["cs", "de", "es"] as const}>
              {(l) => (
                <label class="field">
                  <span class="field-label">
                    <LangPill lang={l}>{l}</LangPill>
                    {LANG_NAME[l]}
                  </span>
                  <input value={draft[l]} onInput={field(l)} />
                </label>
              )}
            </For>
            <div class="field">
              <span class="field-label">Slovní druh</span>
              <CategoryPicker
                value={
                  // A new Czech word loses its class unless the user picks one.
                  draft.ownCategory ?? (draft.cs.trim() === word().cs ? categoryOf(word().grammar) : null)
                }
                onChange={(c) =>
                  setDraft((d) => {
                    d.ownCategory = c;
                  })
                }
              />
              <span class="field-hint">Změna druhu nechá AI znovu napsat věty a tvary.</span>
            </div>
            <For each={langs()}>
              {(lang) => (
                <fieldset class="field">
                  <span class="field-label">
                    <LangPill lang={lang}>{lang}</LangPill>
                    Příklady
                  </span>
                  <For each={draft[`examples_${lang}`]}>
                    {(ex, i) => (
                      <div class="example-edit">
                        <input value={ex.text} onInput={(e) => setExample(lang, i(), "text", e.currentTarget.value)} />
                        <input
                          value={ex.cs}
                          onInput={(e) => setExample(lang, i(), "cs", e.currentTarget.value)}
                          placeholder="česky"
                        />
                      </div>
                    )}
                  </For>
                  <button
                    type="button"
                    class="link"
                    onClick={() =>
                      setDraft((d) => {
                        d[`examples_${lang}`].push({ text: "", cs: "" });
                      })
                    }
                  >
                    <Icon name="plus" size={16} />
                    Přidat větu
                  </button>
                </fieldset>
              )}
            </For>
            <div class="row">
              <button class="btn btn-primary btn-lg" onClick={saveEdit} disabled={saving()}>
                <Show when={saving()} fallback={<Icon name="check" />}>
                  <Spinner />
                </Show>
                Uložit
              </button>
              <button class="btn btn-ghost btn-lg" onClick={() => setEditing(false)}>
                Zrušit
              </button>
            </div>
          </div>
        }
      >
        <div class="word-hero">
          <Cover
            id={word().id}
            text={word()[me.learning].word}
            imageUrl={word().image_url}
            status={word().image_status}
            size="hero"
          />
          <Show when={!drawing()}>
            <Show
              when={word().image_url}
              fallback={
                <div class="hero-cta">
                  <button class="btn" onClick={redraw}>
                    <Icon name="sparkles" />
                    {word().image_status === "failed" ? "Zkusit znovu" : "Nakreslit obrázek"}
                  </button>
                </div>
              }
            >
              <button class="icon-btn on-image hero-action" aria-label="Nakreslit nový obrázek" onClick={redraw}>
                <Icon name="refresh" />
              </button>
            </Show>
          </Show>
        </div>
        <Show when={redrawing()}>
          <RedrawDialog
            prompt={word().image_prompt}
            instructions={word().image_instructions}
            onClose={closeRedraw}
          />
        </Show>

        <div class="word-heading">
          <p class="word-meta">
            {formatDate(word().date, { weekday: true })}
            <Show when={word().created_by}>{(n) => <> · přidal(a) {n()}</>}</Show>
          </p>
          <h1 class="word-target">
            <TermText lang={me.learning} term={word()[me.learning]} />
          </h1>
          <Show when={categoryOf(word().grammar)}>
            {(c) => (
              <div class="word-tags">
                <span class="tag">{CATEGORY_NAME[c()]}</span>
                <GenderTag term={word()[me.learning]} />
                {usage(me.learning)}
              </div>
            )}
          </Show>
          <p class="word-line">
            <LangPill lang="cs">cs</LangPill>
            <span>
              <WordText lang="cs" text={word().cs} />
            </span>
          </p>
          <p class="word-line">
            <LangPill lang={other(me.learning)}>{other(me.learning)}</LangPill>
            <TermText lang={other(me.learning)} term={word()[other(me.learning)]} />
            <GenderTag term={word()[other(me.learning)]} />
            {usage(other(me.learning))}
          </p>
        </div>

        {forms(me.learning)}

        <Switch>
          <Match when={writing() && word().examples_de.length === 0}>
            <div class="job-card shimmer">
              <span class="dots">
                <span />
                <span />
                <span />
              </span>
              Píšu příklady vět…
            </div>
          </Match>
          <Match when={word().examples_status === "failed"}>
            <div class="alert">
              <Icon name="alert" size={18} />
              <span>
                Příklady se nepovedly.{" "}
                <Show when={word().examples_error}>{(why) => <span>{why()}. </span>}</Show>
                <button class="link" onClick={rewrite}>
                  Zkusit znovu
                </button>
              </span>
            </div>
          </Match>
        </Switch>

        <For each={langs()}>
          {(lang) => (
            <Show when={word()[`examples_${lang}`].length > 0}>
              <section class="section">
                <h2 class="section-title">
                  <LangPill lang={lang} size="sm">
                    {lang}
                  </LangPill>
                  Příklady
                </h2>
                <ul class={["examples", lang, { stale: writing() }]}>
                  {/* By position: sentences have no id, and every poll brings a new copy of them. */}
                  <For each={word()[`examples_${lang}`]} keyed={false}>
                    {(ex) => (
                      <li>
                        <span class="ex-text">{ex().text}</span>
                        <span class="ex-cs">{ex().cs}</span>
                      </li>
                    )}
                  </For>
                </ul>
              </section>
            </Show>
          )}
        </For>

        {forms(other(me.learning))}
      </Show>
    </>
  );
}
