import { Match, Show, Switch } from "solid-js";
import type { JobStatus } from "../api";
import Icon from "./Icon";

/** Gradient pairs; each word always gets the same one, so a cover is recognisable before its picture exists. */
const PALETTES: [string, string][] = [
  ["#5b3df5", "#2a78d6"],
  ["#eb6834", "#f5b81c"],
  ["#1baf7a", "#2a78d6"],
  ["#e87ba4", "#6250d6"],
  ["#2a78d6", "#1baf7a"],
  ["#d9480f", "#e87ba4"],
];

/** First letter of the word itself, skipping a leading article: "der Baum" -> "B". */
function monogram(text: string): string {
  const word = text.trim().replace(/^(der|die|das|el|la|los|las|un|una)\s+/i, "");
  return (word[0] ?? "?").toLocaleUpperCase("cs");
}

function palette(id: number): [string, string] {
  return PALETTES[Math.abs(id * 7 + 3) % PALETTES.length];
}

export interface CoverProps {
  id: number;
  /** The word shown on a cover that has no picture yet. */
  text: string;
  imageUrl: string | null;
  status: JobStatus;
  size: "card" | "hero";
}

/**
 * The picture slot of a word, in every state:
 * the illustration, a "drawing" animation while Codex works, or a typographic cover when there is none.
 */
export default function Cover(props: CoverProps) {
  const colors = () => palette(props.id);
  const style = () => ({ "--c1": colors()[0], "--c2": colors()[1] });
  const drawing = () => props.status === "pending";

  return (
    <div class={["cover", `cover-${props.size}`]} style={style()}>
      <Switch>
        <Match when={props.imageUrl}>
          {(src) => (
            <>
              <img
                class={["cover-img", { dimmed: drawing() }]}
                src={src()}
                alt=""
                loading={props.size === "card" ? "lazy" : "eager"}
                onLoad={(e) => e.currentTarget.classList.add("loaded")}
              />
              <Show when={drawing()}>
                <div class="cover-badge">
                  <span class="pencil">
                    <Icon name="pencil" size={14} />
                  </span>
                  Kreslím nový…
                </div>
              </Show>
            </>
          )}
        </Match>
        <Match when={drawing()}>
          <div class="cover-drawing">
            <svg class="doodle" viewBox="0 0 200 120" aria-hidden="true">
              <path class="d1" d="M14 92 C 44 30, 74 30, 96 70 S 146 108, 186 44" />
              <circle class="d2" cx="150" cy="34" r="14" />
              <path class="d3" d="M26 104 H 120" />
            </svg>
            <div class="cover-label">
              <span class="pencil">
                <Icon name="pencil" size={16} />
              </span>
              Kreslím obrázek…
            </div>
            <Show when={props.size === "hero"}>
              <div class="cover-sub">Obvykle to trvá do minuty.</div>
            </Show>
          </div>
        </Match>
        <Match when={true}>
          <div class="cover-type">
            <span class="cover-mono" aria-hidden="true">
              {monogram(props.text)}
            </span>
            <Show when={props.status === "failed"}>
              <div class="cover-badge">
                <Icon name="alert" size={14} />
                {props.size === "hero" ? "Obrázek se nepovedl" : "Nepovedlo se"}
              </div>
            </Show>
          </div>
        </Match>
      </Switch>
    </div>
  );
}
