import { createMemo, createSignal, For, onSettled, Show } from "solid-js";
import type { Lang } from "../api";
import { formatDate } from "../lib";

export interface BarSeries {
  name: string;
  lang: Lang;
  /** date -> [score, total] */
  days: Map<string, [number, number]>;
}

const H = 190;
const PAD = { top: 12, right: 4, bottom: 38, left: 26 };
const plotH = H - PAD.top - PAD.bottom;
const WEEKDAY = ["Ne", "Po", "Út", "St", "Čt", "Pá", "So"];

/** Grouped bars: one bar per person per day, height = share of correct answers on a 0-10 scale. */
export default function DailyBars(props: { series: BarSeries[]; dates: string[]; today: string }) {
  const [W, setW] = createSignal(600);
  const [hover, setHover] = createSignal<number | null>(null);
  let plotEl: HTMLDivElement | undefined;
  onSettled(() => {
    if (!plotEl) return;
    const ro = new ResizeObserver(([e]) => setW(Math.max(280, Math.round(e.contentRect.width))));
    ro.observe(plotEl);
    return () => ro.disconnect();
  });

  const slot = () => (W() - PAD.left - PAD.right) / Math.max(1, props.dates.length);
  const barW = () => Math.max(4, Math.min(18, (slot() - 4) / Math.max(1, props.series.length) - 2));
  const groupW = () => props.series.length * barW() + (props.series.length - 1) * 2;
  const x0 = (i: number) => PAD.left + i * slot() + (slot() - groupW()) / 2;
  const y = (v: number) => PAD.top + plotH - (v / 10) * plotH;
  const value = (s: BarSeries, date: string) => {
    const d = s.days.get(date);
    return d && d[1] > 0 ? (d[0] / d[1]) * 10 : null;
  };

  /** Bar with rounded top corners, anchored to the baseline. */
  const bar = (x: number, v: number) => {
    const w = barW();
    const top = y(v);
    const base = y(0);
    const r = Math.min(4, w / 2, base - top);
    if (base - top < 1) return `M${x},${base - 2} h${w} v2 h${-w}z`;
    return `M${x},${base} V${top + r} Q${x},${top} ${x + r},${top} H${x + w - r} Q${x + w},${top} ${x + w},${top + r} V${base} Z`;
  };

  const hasData = createMemo(() => props.series.some((s) => props.dates.some((d) => value(s, d) !== null)));

  const onMove = (e: PointerEvent) => {
    const rect = (e.currentTarget as SVGSVGElement).getBoundingClientRect();
    const px = ((e.clientX - rect.left) / rect.width) * W() - PAD.left;
    const i = Math.floor(px / slot());
    setHover(i >= 0 && i < props.dates.length ? i : null);
  };

  const dayLabel = (iso: string) => {
    const d = new Date(`${iso}T12:00:00Z`);
    return WEEKDAY[d.getUTCDay()];
  };

  return (
    <div class="chart bars">
      <div class="chart-legend">
        <For each={props.series}>
          {(s) => (
            <span class="legend-item">
              <span class={["legend-dot", s.lang]} />
              {s.name}
            </span>
          )}
        </For>
      </div>
      <div class="chart-plot" ref={(el) => (plotEl = el)}>
        <svg
          viewBox={`0 0 ${W()} ${H}`}
          role="img"
          aria-label="Skóre v kvízu za posledních 14 dní"
          onPointerMove={onMove}
          onPointerLeave={() => setHover(null)}
        >
          <Show when={hover() !== null}>
            <rect
              class="hover-band"
              x={PAD.left + hover()! * slot() + 2}
              y={PAD.top - 6}
              width={slot() - 4}
              height={plotH + 6}
              rx="8"
            />
          </Show>
          <For each={[0, 5, 10]}>
            {(t) => (
              <>
                <line class="grid" x1={PAD.left} x2={W() - PAD.right} y1={y(t)} y2={y(t)} />
                <text class="axis" x={PAD.left - 8} y={y(t) + 4} text-anchor="end">
                  {t}
                </text>
              </>
            )}
          </For>
          <For each={props.dates}>
            {(date, i) => (
              <>
                <For each={props.series}>
                  {(s, si) => (
                    <Show when={value(s, date) !== null}>
                      <path class={["bar", s.lang]} d={bar(x0(i()) + si() * (barW() + 2), value(s, date)!)} />
                    </Show>
                  )}
                </For>
                <text
                  class={["axis", { today: date === props.today }]}
                  x={PAD.left + i() * slot() + slot() / 2}
                  y={H - 20}
                  text-anchor="middle"
                >
                  {dayLabel(date)}
                </text>
                <text
                  class={["axis", "small", { today: date === props.today }]}
                  x={PAD.left + i() * slot() + slot() / 2}
                  y={H - 6}
                  text-anchor="middle"
                >
                  {Number(date.slice(8))}.
                </text>
              </>
            )}
          </For>
        </svg>
        <Show when={!hasData()}>
          <div class="bars-empty">Za posledních 14 dní ještě nikdo nehrál.</div>
        </Show>
        <Show when={hover() !== null}>
          <div
            class="chart-tooltip"
            style={{
              left: `${((PAD.left + (hover()! + 0.5) * slot()) / W()) * 100}%`,
              transform: hover()! > props.dates.length / 2 ? "translateX(calc(-100% - 14px))" : "translateX(14px)",
            }}
          >
            <strong>{formatDate(props.dates[hover()!], { weekday: true })}</strong>
            <For each={props.series}>
              {(s) => {
                const d = () => s.days.get(props.dates[hover()!]);
                return (
                  <span class="tooltip-row">
                    <span class={["legend-dot", s.lang]} />
                    {s.name}: {d() ? `${d()![0]} z ${d()![1]}` : "nehráno"}
                  </span>
                );
              }}
            </For>
          </div>
        </Show>
      </div>
    </div>
  );
}
