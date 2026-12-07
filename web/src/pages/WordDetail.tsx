import { createSignal, createStore, For, Match, onSettled, Show, snapshot, Switch, useContext } from "solid-js";
import { useNavigate, useParams } from "@solidjs/router";
import { api, type Example, type Lang, type WordDetail as Word } from "../api";
import Cover from "../components/Cover";
import Icon from "../components/Icon";
import RedrawDialog, { type RedrawRequest } from "../components/RedrawDialog";
import { confirmDialog, LangPill, Menu, Spinner, toast } from "../components/ui";
import { formatDate, LANG_NAME, MeContext, other, todayIso } from "../lib";

type Draft = {
  date: string;
  cs: string;
  de: string;
  es: string;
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
          toast("Příklady se nepovedly. Zkus to znovu.", "error");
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
      d.de = w.de;
      d.es = w.es;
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

  const field = (key: "date" | "cs" | "de" | "es") => (e: { currentTarget: { value: string } }) => {
    const v = e.currentTarget.value;
    setDraft((d) => {
      d[key] = v;
    });
  };

  const exampleField =
    (lang: Lang, i: number, key: keyof Example) => (e: { currentTarget: { value: string } }) => {
      const v = e.currentTarget.value;
      setDraft((d) => {
        d[`examples_${lang}`][i][key] = v;
      });
    };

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
              { label: "Nové věty", icon: "refresh", onSelect: rewrite, disabled: writing() },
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
                        <input value={ex.text} onInput={exampleField(lang, i(), "text")} />
                        <input value={ex.cs} onInput={exampleField(lang, i(), "cs")} placeholder="česky" />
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
            text={word()[me.learning]}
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
          <h1 class="word-target">{word()[me.learning]}</h1>
          <p class="word-line">
            <LangPill lang="cs">cs</LangPill>
            {word().cs}
          </p>
          <p class="word-line">
            <LangPill lang={other(me.learning)}>{other(me.learning)}</LangPill>
            {word()[other(me.learning)]}
          </p>
        </div>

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
                  <For each={word()[`examples_${lang}`]}>
                    {(ex) => (
                      <li>
                        <span class="ex-text">{ex.text}</span>
                        <span class="ex-cs">{ex.cs}</span>
                      </li>
                    )}
                  </For>
                </ul>
              </section>
            </Show>
          )}
        </For>
      </Show>
    </>
  );
}
