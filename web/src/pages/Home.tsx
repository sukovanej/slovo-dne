import { createMemo, For, Loading, Match, onSettled, refresh, Show, Switch, useContext } from "solid-js";
import { api, type QuizState, type Stats } from "../api";
import Cover from "../components/Cover";
import Icon from "../components/Icon";
import { LangPill } from "../components/ui";
import { formatDate, LANG_ACC, MeContext, other, plural, todayIso } from "../lib";
import { TermText, WordText } from "../components/Grammar";

export default function Home() {
  const me = useContext(MeContext);
  const today = createMemo(() => api.today());
  const quiz = createMemo(() => api.quiz());
  const stats = createMemo(() => api.stats());

  // Pick up today's picture when it finishes drawing.
  onSettled(() => {
    const timer = setInterval(() => {
      if (today().word?.image_status === "pending") refresh(today);
    }, 5000);
    return () => clearInterval(timer);
  });

  return (
    <>
      <div class="hello">
        <p class="eyebrow">{formatDate(todayIso(), { weekday: true })}</p>
        <h1 class="page-title">Učíš se {LANG_ACC[me.learning]}</h1>
      </div>

      <Loading fallback={<div class="skeleton" style={{ height: "360px" }} />}>
        <Show
          when={today().word}
          fallback={
            <div class="empty-cta">
              <div class="bubble">
                <Icon name="sparkles" size={28} />
              </div>
              <p class="cta-title display" style={{ color: "var(--ink)" }}>
                Jaké je dnešní slovo?
              </p>
              <p class="muted">Vymyslete ho spolu a přidejte. AI dodá věty i obrázek.</p>
              <a class="btn btn-accent btn-lg" href="/slova/nove">
                <Icon name="plus" />
                Přidat dnešní slovo
              </a>
            </div>
          }
        >
          {(w) => (
            <a class="hero-word" href={`/slova/${w().id}`}>
              <Cover
                id={w().id}
                text={w()[me.learning].word}
                imageUrl={w().image_url}
                status={w().image_status}
                size="hero"
              />
              <div class="hero-body">
                <span class="eyebrow">Dnešní slovo</span>
                <span class="hero-target">
                  <TermText lang={me.learning} term={w()[me.learning]} />
                </span>
                <span class="hero-cs">
                  <WordText lang="cs" text={w().cs} />
                </span>
                <span class="hero-other">
                  <LangPill lang={other(me.learning)} size="sm">
                    {other(me.learning)}
                  </LangPill>
                  <TermText lang={other(me.learning)} term={w()[other(me.learning)]} />
                </span>
              </div>
            </a>
          )}
        </Show>
      </Loading>

      <Loading fallback={<div class="skeleton" />}>
        <QuizCta quiz={quiz()} />
        <Duo quiz={quiz()} stats={stats()} />
      </Loading>
    </>
  );
}

function QuizCta(props: { quiz: QuizState }) {
  return (
    <Switch>
      <Match when={props.quiz.status === "ready"}>
        <div class="cta-card">
          <span class="cta-icon">
            <Icon name="bolt" size={120} stroke={1.5} />
          </span>
          <p class="cta-title">Dnešní kvíz čeká</p>
          <p class="cta-sub">Až 10 otázek, pět možností, jeden pokus. Jdeš na to?</p>
          <a class="btn btn-lg" href="/kviz">
            Spustit kvíz
            <Icon name="arrow" />
          </a>
        </div>
      </Match>
      <Match when={props.quiz.status === "in_progress"}>
        <div class="cta-card">
          <span class="cta-icon">
            <Icon name="bolt" size={120} stroke={1.5} />
          </span>
          <p class="cta-title">
            Rozehráno: {props.quiz.index} z {props.quiz.total}
          </p>
          <p class="cta-sub">Dokonči to, pokus se počítá.</p>
          <a class="btn btn-lg" href="/kviz">
            Pokračovat
            <Icon name="arrow" />
          </a>
        </div>
      </Match>
      <Match when={props.quiz.status === "done"}>
        <div class="cta-card done">
          <span class="cta-icon">
            <Icon name="trophy" size={120} stroke={1.5} />
          </span>
          <p class="cta-title">
            Dnes máš {props.quiz.score} z {props.quiz.total}
          </p>
          <p class="cta-sub">Další kvíz bude zítra.</p>
          <a class="btn" href="/kviz">
            Ukázat odpovědi
          </a>
        </div>
      </Match>
    </Switch>
  );
}

function Duo(props: { quiz: QuizState; stats: Stats }) {
  const people = () =>
    props.stats.users.map((u) => {
      const partner = props.quiz.partners.find((p) => p.name === u.name);
      const status = u.is_me
        ? props.quiz.status === "done"
          ? { text: `Dnes ${props.quiz.score}/${props.quiz.total}`, good: true }
          : { text: props.quiz.status === "in_progress" ? "Právě hraješ" : "Dnes ještě nic", good: false }
        : partner?.finished
          ? { text: `Dnes ${partner.score}/${partner.total}`, good: true }
          : { text: partner?.total ? "Právě hraje" : "Dnes ještě nic", good: false };
      return { ...u, status };
    });
  return (
    <div class="duo">
      <For each={people()}>
        {(p) => (
          <div class="person">
            <span class={["avatar", p.learning]}>{p.name.slice(0, 1)}</span>
            <div>
              <div class="person-name">{p.name}</div>
              <div class={["person-status", { good: p.status.good }]}>{p.status.text}</div>
              <Show when={p.streak > 0}>
                <div class="streak" title="Dní v řadě">
                  <Icon name="flame" size={14} />
                  {p.streak} {plural(p.streak, "den", "dny", "dní")}
                </div>
              </Show>
            </div>
          </div>
        )}
      </For>
    </div>
  );
}
