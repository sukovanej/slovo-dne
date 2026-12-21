import { createMemo, createSignal, For, Match, onSettled, refresh, Show, Switch, useContext } from "solid-js";
import { api, type WordSummary } from "../api";
import Icon from "../components/Icon";
import WordCard from "../components/WordCard";
import { addDays, formatDate, MeContext, plural, termText, todayIso } from "../lib";

const fold = (s: string) =>
  s
    .toLowerCase()
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "");

type Item = { kind: "word"; date: string; word: WordSummary } | { kind: "missing"; date: string };

export default function Words() {
  const me = useContext(MeContext);
  const words = createMemo(() => api.words());
  const [query, setQuery] = createSignal("");

  // Pick up pictures that finish drawing while the list is open.
  onSettled(() => {
    const timer = setInterval(() => {
      if (words().some((w) => w.image_status === "pending")) refresh(words);
    }, 5000);
    return () => clearInterval(timer);
  });

  /** Every day from the start date to today. */
  const allDays = createMemo(() => {
    const start = me.start_date;
    const today = todayIso();
    if (!start || start > today) return [];
    const out: string[] = [];
    for (let d = start; d <= today; d = addDays(d, 1)) out.push(d);
    return out;
  });

  const missing = createMemo(() => {
    const have = new Set(words().map((w) => w.date));
    return allDays().filter((d) => !have.has(d));
  });

  /** Words and gaps in one timeline, newest first. Searching shows only matching words. */
  const items = createMemo<Item[]>(() => {
    const q = fold(query().trim());
    if (q) {
      return words()
        .filter((w) => [w.cs, termText(w.de), termText(w.es)].some((t) => fold(t).includes(q)))
        .map((w) => ({ kind: "word", date: w.date, word: w }));
    }
    const list: Item[] = [
      ...words().map((w): Item => ({ kind: "word", date: w.date, word: w })),
      ...missing().map((d): Item => ({ kind: "missing", date: d })),
    ];
    return list.sort((a, b) => b.date.localeCompare(a.date));
  });

  const covered = () => allDays().length - missing().length;
  const pct = () => (allDays().length ? Math.round((covered() / allDays().length) * 100) : 100);

  return (
    <>
      <div class="page-head">
        <div>
          <p class="eyebrow">Vaše sbírka</p>
          <h1 class="page-title">
            {words().length} {plural(words().length, "slovo", "slova", "slov")}
          </h1>
        </div>
        <a class="btn btn-accent" href="/slova/nove">
          <Icon name="plus" />
          Přidat
        </a>
      </div>

      <Show when={allDays().length > 0}>
        <div class={["coverage", { complete: missing().length === 0 }]}>
          <div class="coverage-text">
            <Switch>
              <Match when={missing().length === 0}>
                <strong>Žádný den nechybí.</strong>
                <span>
                  Slovo pro všech {allDays().length} {plural(allDays().length, "den", "dny", "dní")} od{" "}
                  {formatDate(me.start_date!)}.
                </span>
              </Match>
              <Match when={true}>
                <strong>
                  {missing().length === 1
                    ? "Chybí 1 den"
                    : `Chybí ${missing().length} ${plural(missing().length, "den", "dny", "dní")}`}
                </strong>
                <span>
                  Máte {covered()} z {allDays().length} od {formatDate(me.start_date!)}.
                </span>
              </Match>
            </Switch>
          </div>
          <div class="coverage-bar" role="progressbar" aria-valuenow={pct()} aria-valuemin={0} aria-valuemax={100}>
            <span style={{ width: `${pct()}%` }} />
          </div>
          <Show when={missing().length > 0}>
            <a class="btn btn-sm" href={`/slova/nove?date=${missing()[missing().length - 1]}`}>
              Doplnit nejstarší
              <Icon name="arrow" size={16} />
            </a>
          </Show>
        </div>
      </Show>

      <Show when={words().length > 3}>
        <label class="search">
          <svg
            class="icon"
            width="18"
            height="18"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            aria-hidden="true"
          >
            <circle cx="11" cy="11" r="7" />
            <path d="m20 20-3.5-3.5" />
          </svg>
          <input
            type="search"
            placeholder="Hledat česky, německy nebo španělsky"
            value={query()}
            onInput={(e) => setQuery(e.currentTarget.value)}
          />
        </label>
      </Show>

      <Show
        when={items().length > 0}
        fallback={
          <Show
            when={query().trim()}
            fallback={
              <div class="empty-cta">
                <div class="bubble">
                  <Icon name="book" size={28} />
                </div>
                <p class="muted">Zatím tu nic není. Přidejte první slovo.</p>
              </div>
            }
          >
            <p class="muted center">Nic takového nemáte.</p>
          </Show>
        }
      >
        <div class="word-grid">
          {/* Keyed by what each card is, so a search or a refetch keeps the cards it still shows. */}
          <For each={items()} keyed={(item) => (item.kind === "word" ? `word-${item.word.id}` : item.date)}>
            {(item) => {
              const word = () => {
                const i = item();
                return i.kind === "word" ? i.word : null;
              };
              return (
                <Show when={word()} fallback={<MissingCard date={item().date} />}>
                  {(w) => <WordCard word={w()} learning={me.learning} />}
                </Show>
              );
            }}
          </For>
        </div>
      </Show>
    </>
  );
}

function MissingCard(props: { date: string }) {
  return (
    <a class="missing-card" href={`/slova/nove?date=${props.date}`}>
      <div class="missing-slot">
        <span class="missing-plus">
          <Icon name="plus" size={26} stroke={2.5} />
        </span>
      </div>
      <div class="word-card-body">
        <span class="word-card-date">{formatDate(props.date, { weekday: true })}</span>
        <span class="missing-title">Chybí slovo</span>
        <span class="missing-cta">Doplnit</span>
      </div>
    </a>
  );
}
