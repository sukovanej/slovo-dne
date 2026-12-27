import { createMemo, For, Show, useContext } from "solid-js";
import { api, type Stats as StatsData } from "../api";
import DailyBars, { type BarSeries } from "../components/DailyBars";
import Icon from "../components/Icon";
import { LangPill } from "../components/ui";
import { addDays, formatDate, LANG_NAME, MeContext, plural } from "../lib";
import { TermText } from "../components/Grammar";

type User = StatsData["users"][number];

const WEEKS = 12;

/** Monday of the week containing `iso`. */
function mondayOf(iso: string): string {
  const d = new Date(`${iso}T12:00:00Z`);
  const shift = (d.getUTCDay() + 6) % 7;
  return addDays(iso, -shift);
}

export default function Stats() {
  const stats = createMemo(() => api.stats());

  const lastDays = (n: number) => {
    const out: string[] = [];
    for (let i = n - 1; i >= 0; i--) out.push(addDays(stats().today, -i));
    return out;
  };

  const series = createMemo<BarSeries[]>(() =>
    stats().users.map((u) => ({
      name: u.name,
      lang: u.learning,
      days: new Map(u.days.map((d) => [d.date, [d.score, d.total] as [number, number]])),
    })),
  );

  return (
    <>
      <div>
        <p class="eyebrow">Jak vám to jde</p>
        <h1 class="page-title">Statistiky</h1>
      </div>

      <TeamWeek users={stats().users} today={stats().today} wordCount={stats().word_count} />

      <div class="people-grid">
        <For each={stats().users}>{(u) => <PersonCard user={u} today={stats().today} />}</For>
      </div>

      <section class="card">
        <h2 class="section-title">Posledních 14 dní</h2>
        <DailyBars series={series()} dates={lastDays(14)} today={stats().today} />
      </section>
    </>
  );
}

const WEEKDAY_SHORT = ["Ne", "Po", "Út", "St", "Čt", "Pá", "So"];

/** A shared view of the week: what you did together, never who beat whom. */
function TeamWeek(props: { users: User[]; today: string; wordCount: number }) {
  const me = useContext(MeContext);
  const days = () => {
    const out: string[] = [];
    for (let i = 6; i >= 0; i--) out.push(addDays(props.today, -i));
    return out;
  };
  const played = (u: User, date: string) => u.days.some((d) => d.date === date);
  const weekCorrect = (u: User) =>
    u.days.filter((d) => d.date >= days()[0]).reduce((s, d) => s + d.score, 0);
  const total = () => props.users.reduce((s, u) => s + weekCorrect(u), 0);

  /** Consecutive days (ending today, or yesterday if today isn't finished) on which you both played. */
  const sharedStreak = () => {
    const both = (d: string) => props.users.length > 0 && props.users.every((u) => played(u, d));
    let day = both(props.today) ? props.today : addDays(props.today, -1);
    let n = 0;
    while (both(day)) {
      n++;
      day = addDays(day, -1);
    }
    return n;
  };

  const sinceStart = () => {
    if (!me.start_date || me.start_date > props.today) return null;
    let n = 0;
    for (let d = me.start_date; d <= props.today; d = addDays(d, 1)) n++;
    return n;
  };

  const caption = () => {
    const s = sharedStreak();
    if (s >= 2) return `Už ${s} ${plural(s, "den", "dny", "dní")} v kuse jste hráli oba. Krásná série!`;
    if (s === 1)
      return props.users.every((u) => played(u, props.today))
        ? "Dnes jste hráli oba. Zítra to zopakujte a série poroste!"
        : "Včera jste hráli oba. Dnes to zopakujte!";
    if (total() === 0) return "Tenhle týden je ještě před vámi. Kdo začne?";
    return "Zahrajte si oba ve stejný den a rozjeďte společnou sérii.";
  };

  return (
    <section class="team">
      <div class="team-top">
        <div>
          <p class="team-eyebrow">Spolu za 7 dní</p>
          <p class="team-total">
            {total()} <span>{plural(total(), "správná odpověď", "správné odpovědi", "správných odpovědí")}</span>
          </p>
        </div>
        <div class="team-avatars">
          <For each={props.users}>{(u) => <span class={["avatar", u.learning]}>{u.name.slice(0, 1)}</span>}</For>
        </div>
      </div>

      <Show when={total() > 0}>
        <div class="team-bar" aria-hidden="true">
          <For each={props.users}>
            {(u) => (
              <Show when={weekCorrect(u) > 0}>
                <span class={u.learning} style={{ flex: weekCorrect(u) }} />
              </Show>
            )}
          </For>
        </div>
        <div class="team-split">
          <For each={props.users}>
            {(u) => (
              <span>
                <span class={["legend-dot", u.learning]} /> {u.name} {weekCorrect(u)}
              </span>
            )}
          </For>
        </div>
      </Show>

      <div class="team-days">
        <For each={days()}>
          {(d) => {
            const who = () => props.users.filter((u) => played(u, d));
            const all = () => who().length === props.users.length && props.users.length > 0;
            return (
              <div class={["team-day", { all: all(), some: who().length > 0 && !all(), today: d === props.today }]}>
                <span class="team-day-dot">
                  <Show
                    when={all()}
                    fallback={
                      <span class="team-day-people">
                        <For each={props.users}>
                          {(u) => <span class={[u.learning, { on: played(u, d) }]} />}
                        </For>
                      </span>
                    }
                  >
                    <Icon name="check" size={16} stroke={3} />
                  </Show>
                </span>
                <span class="team-day-label">{WEEKDAY_SHORT[new Date(`${d}T12:00:00Z`).getUTCDay()]}</span>
              </div>
            );
          }}
        </For>
      </div>

      <p class="team-caption">{caption()}</p>

      <div class="team-strip">
        <div>
          <strong>{sharedStreak()}</strong>
          <span>společná série</span>
        </div>
        <div>
          <strong>{props.wordCount}</strong>
          <span>{plural(props.wordCount, "slovo", "slova", "slov")}</span>
        </div>
        <div>
          <strong>{sinceStart() ?? "–"}</strong>
          <span>{plural(sinceStart() ?? 0, "den", "dny", "dní")} spolu</span>
        </div>
      </div>
    </section>
  );
}

function PersonCard(props: { user: User; today: string }) {
  const u = () => props.user;
  const byDate = createMemo(() => new Map(u().days.map((d) => [d.date, d])));

  /** 12 weeks of cells, Monday-first columns, ending with the current week. */
  const weeks = createMemo(() => {
    const start = addDays(mondayOf(props.today), -7 * (WEEKS - 1));
    return Array.from({ length: WEEKS }, (_, w) =>
      Array.from({ length: 7 }, (_, d) => {
        const date = addDays(start, w * 7 + d);
        const day = byDate().get(date);
        const level = !day || day.total === 0 ? 0 : 1 + Math.min(3, Math.floor((day.score / day.total) * 4 - 0.0001));
        return { date, day, level, future: date > props.today };
      }),
    );
  });

  return (
    <section class="card person-card">
      <div class="person-head">
        <span class={["avatar", u().learning]}>{u().name.slice(0, 1)}</span>
        <div class="person-id">
          <span class="person-name">
            {u().name}
            {u().is_me ? " (ty)" : ""}
          </span>
          <LangPill lang={u().learning} size="sm">
            {LANG_NAME[u().learning]}
          </LangPill>
        </div>
        <div class={["streak-badge", { hot: u().streak > 0, blazing: u().streak >= 7 }]}>
          <span class="flame">
            <Icon name="flame" size={18} />
          </span>
          <strong>{u().streak}</strong>
          <span>{plural(u().streak, "den", "dny", "dní")}</span>
        </div>
      </div>

      <div class={["heatmap", u().learning]} role="img" aria-label={`Odehrané dny za ${WEEKS} týdnů`}>
        <For each={weeks()}>
          {(week) => (
            <div class="heat-col">
              <For each={week}>
                {(c) => (
                  <span
                    class={[`heat-${c.level}`, { future: c.future, today: c.date === props.today }]}
                    title={
                      c.future
                        ? ""
                        : `${formatDate(c.date)}: ${c.day ? `${c.day.score} z ${c.day.total}` : "nehráno"}`
                    }
                  />
                )}
              </For>
            </div>
          )}
        </For>
      </div>
      <div class="heat-legend">
        <span>před {WEEKS} týdny</span>
        <span class="heat-scale">
          méně
          <span class={["heat-swatches", u().learning]}>
            <span class="heat-1" />
            <span class="heat-2" />
            <span class="heat-3" />
            <span class="heat-4" />
          </span>
          více správně
        </span>
      </div>

      <div class="metrics">
        <div>
          <strong>
            {u().best_streak} {plural(u().best_streak, "den", "dny", "dní")}
          </strong>
          <span>rekord</span>
        </div>
        <div>
          <strong>{u().days.length ? `${Math.round(u().average)} %` : "–"}</strong>
          <span>úspěšnost</span>
        </div>
        <div>
          <strong>{u().perfect_days}×</strong>
          <span>bez chyby</span>
        </div>
      </div>

      <div class="hardest">
        <h3 class="section-title">Nejvíc zlobí</h3>
        <Show
          when={u().hardest.length > 0}
          fallback={<p class="muted hardest-empty">Zatím žádná chyba. Jen tak dál!</p>}
        >
          <ul>
            <For each={u().hardest}>
              {(w) => (
                <li>
                  <a href={`/slova/${w.word_id}`}>
                    <span class="hard-word">
                      <strong>
                        <TermText lang={u().learning} term={w[u().learning]} />
                      </strong>
                      <span>{w.cs}</span>
                    </span>
                    <span class="miss-chip">
                      {w.misses}× vedle
                    </span>
                  </a>
                </li>
              )}
            </For>
          </ul>
        </Show>
      </div>
    </section>
  );
}
