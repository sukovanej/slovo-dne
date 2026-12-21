import { createMemo, createSignal, For, Show } from "solid-js";
import { useLocation, useNavigate } from "@solidjs/router";
import { api, type Candidate, type Category, type Lang, type Suggestions } from "../api";
import { CategoryPicker } from "../components/Grammar";
import Icon from "../components/Icon";
import { LangPill, Spinner, toast } from "../components/ui";
import { formatDate, LANG_NAME, todayIso } from "../lib";

export default function AddWord() {
  const location = useLocation();
  const navigate = useNavigate();
  const words = createMemo(() => api.words());

  // Seeded from ?date= (the "fill in a missing day" links); follows the link if it changes.
  const [date, setDate] = createSignal(() => new URLSearchParams(location.search).get("date") || todayIso());
  const [cs, setCs] = createSignal("");
  const [hint, setHint] = createSignal("");
  const [showHint, setShowHint] = createSignal(false);
  const [manual, setManual] = createSignal(false);
  const [de, setDe] = createSignal("");
  const [es, setEs] = createSignal("");
  /** The class the user picked; null until they touch the picker. */
  const [ownCategory, setOwnCategory] = createSignal<Category | null>(null);
  const [suggestions, setSuggestions] = createSignal<Suggestions | null>(null);
  /** The Czech term the suggestions (and their picture brief) were made for. */
  const [suggestedFor, setSuggestedFor] = createSignal("");
  /** The picture brief as the user typed it; null until they touch the field. */
  const [ownPrompt, setOwnPrompt] = createSignal<string | null>(null);
  const [suggesting, setSuggesting] = createSignal(false);
  const [saving, setSaving] = createSignal(false);

  const takenBy = createMemo(() => words().find((w) => w.date === date()));
  const setters: Record<Lang, (v: string) => void> = { de: setDe, es: setEs };
  const values: Record<Lang, () => string> = { de, es };
  const showTranslations = () => manual() || suggestions() !== null;
  // The AI brief describes the word it was suggested for; a changed word gets a fresh one.
  const imagePrompt = () =>
    ownPrompt() ?? (suggestedFor() === cs().trim() ? (suggestions()?.image_prompt ?? "") : "");
  // The picker previews the suggested class, but only a clicked one is sent: otherwise the AI
  // decides again when it writes the examples.
  const category = () => ownCategory() ?? (suggestedFor() === cs().trim() ? (suggestions()?.category ?? null) : null);

  const suggest = async (e: Event) => {
    e.preventDefault();
    if (!cs().trim() || suggesting()) return;
    setSuggesting(true);
    try {
      const s = await api.suggest(cs().trim(), hint().trim());
      setSuggestions(s);
      setSuggestedFor(cs().trim());
      if (s.de[0]) setDe(s.de[0].term);
      if (s.es[0]) setEs(s.es[0].term);
      setOwnCategory(null);
    } catch (err) {
      toast((err as Error).message, "error");
    } finally {
      setSuggesting(false);
    }
  };

  const save = async () => {
    setSaving(true);
    try {
      const w = await api.createWord({
        date: date(),
        cs: cs().trim(),
        de: de().trim(),
        es: es().trim(),
        image_prompt: imagePrompt().trim() || undefined,
        category: ownCategory() ?? undefined,
      });
      toast("Uloženo. Věty a obrázek se připravují.", "success");
      navigate(`/slova/${w.id}`);
    } catch (err) {
      toast((err as Error).message, "error");
      setSaving(false);
    }
  };

  const canSave = () => !saving() && !takenBy() && cs().trim() && de().trim() && es().trim();

  const Choices = (p: { lang: Lang; items: Candidate[] }) => (
    <div class="choices" role="radiogroup">
      <For each={p.items}>
        {(c) => (
          <button
            type="button"
            role="radio"
            aria-checked={values[p.lang]() === c.term ? "true" : "false"}
            class={["choice", { selected: values[p.lang]() === c.term }]}
            onClick={() => setters[p.lang](c.term)}
          >
            <span class="tick">
              <Icon name="check" size={14} stroke={3} />
            </span>
            <span>
              <span class="choice-term">{c.term}</span>
              <span class="choice-note">{c.note}</span>
            </span>
          </button>
        )}
      </For>
    </div>
  );

  return (
    <>
      <div class="word-top">
        <button class="icon-btn" aria-label="Zpět" onClick={() => history.back()}>
          <Icon name="back" />
        </button>
      </div>
      <div>
        <p class="eyebrow">Nové slovo</p>
        <h1 class="page-title">Co se naučíte?</h1>
      </div>

      <form class="card form" onSubmit={suggest}>
        <label class="field">
          <span class="field-label">
            <LangPill lang="cs">cs</LangPill>
            Česky
          </span>
          <input
            class="big"
            value={cs()}
            onInput={(e) => setCs(e.currentTarget.value)}
            placeholder="snídaně"
            autocomplete="off"
            autofocus
          />
        </label>
        <Show
          when={showHint()}
          fallback={
            <button type="button" class="link" onClick={() => setShowHint(true)}>
              <Icon name="plus" size={16} />
              Upřesnit význam pro AI
            </button>
          }
        >
          <label class="field">
            <span class="field-label">Upřesnění pro AI</span>
            <input
              value={hint()}
              onInput={(e) => setHint(e.currentTarget.value)}
              placeholder="např. ve smyslu „dohodnuto“"
              autocomplete="off"
            />
          </label>
        </Show>
        <label class="field">
          <span class="field-label">
            <Icon name="calendar" size={16} />
            Den
          </span>
          <input type="date" value={date()} max={todayIso()} onInput={(e) => setDate(e.currentTarget.value)} />
        </label>
        <Show when={takenBy()}>
          {(w) => (
            <p class="alert">
              <Icon name="alert" size={18} />
              {formatDate(w().date)} už máte „{w().cs}“. Vyber jiný den.
            </p>
          )}
        </Show>
        <button class="btn btn-accent btn-lg" type="submit" disabled={suggesting() || !cs().trim()}>
          <Show when={suggesting()} fallback={<Icon name="sparkles" />}>
            <Spinner />
          </Show>
          {suggesting() ? "Hledám překlady…" : suggestions() ? "Navrhnout znovu" : "Navrhnout překlady"}
        </button>
      </form>

      <Show
        when={showTranslations()}
        fallback={
          <button type="button" class="link" style={{ "align-self": "center" }} onClick={() => setManual(true)}>
            Napsat překlady ručně
          </button>
        }
      >
        <div class="card form">
          <div class="field">
            <span class="field-label">Slovní druh</span>
            <CategoryPicker value={category()} onChange={setOwnCategory} />
            <Show when={!ownCategory()}>
              <span class="field-hint">Když nevybereš, určí ho AI.</span>
            </Show>
          </div>
          <For each={["de", "es"] as Lang[]}>
            {(lang) => (
              <div class="field">
                <span class="field-label">
                  <LangPill lang={lang}>{lang}</LangPill>
                  {LANG_NAME[lang]}
                </span>
                <Show when={suggestions()}>{(s) => <Choices lang={lang} items={s()[lang]} />}</Show>
                <input
                  value={values[lang]()}
                  onInput={(e) => setters[lang](e.currentTarget.value)}
                  placeholder={suggestions() ? "nebo napiš vlastní" : lang === "de" ? "das Frühstück" : "el desayuno"}
                  autocomplete="off"
                />
              </div>
            )}
          </For>
          <label class="field">
            <span class="field-label">
              <Icon name="image" size={16} />
              Co nakreslit
            </span>
            <textarea
              rows={3}
              value={imagePrompt()}
              onInput={(e) => setOwnPrompt(e.currentTarget.value)}
              placeholder="např. dva lidé snídají na balkoně"
            />
            <span class="field-hint">Když to necháš prázdné, obrázek vznikne podle slova.</span>
          </label>
          <button class="btn btn-primary btn-lg btn-wide" type="button" disabled={!canSave()} onClick={save}>
            <Show when={saving()} fallback={<Icon name="check" />}>
              <Spinner />
            </Show>
            Uložit slovo
          </button>
        </div>
      </Show>
    </>
  );
}
