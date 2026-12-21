import { createEffect, createSignal, For, onFlush, onSettled, Show, type ParentComponent } from "solid-js";
import type { JSX } from "@solidjs/web";
import Icon, { type IconName } from "./Icon";

/* ------------------------------------------------------------------ Confirm dialog */

interface ConfirmOptions {
  title: string;
  message?: string;
  confirmLabel?: string;
  cancelLabel?: string;
  danger?: boolean;
  icon?: IconName;
}

const [pendingConfirm, setPendingConfirm] = createSignal<
  (ConfirmOptions & { resolve: (ok: boolean) => void }) | null
>(null);

/** Promise-based replacement for window.confirm, rendered by <DialogHost />. */
export function confirmDialog(opts: ConfirmOptions): Promise<boolean> {
  return new Promise((resolve) => setPendingConfirm({ ...opts, resolve }));
}

export function DialogHost() {
  let dialog: HTMLDialogElement | undefined;
  const close = (ok: boolean) => {
    const p = pendingConfirm();
    if (!p) return;
    setPendingConfirm(null);
    p.resolve(ok);
  };
  createEffect(
    () => pendingConfirm() !== null,
    (open) => {
      if (!dialog) return;
      if (open && !dialog.open) dialog.showModal();
      if (!open && dialog.open) dialog.close();
    },
  );
  return (
    <dialog
      ref={(el) => (dialog = el)}
      class="dialog"
      onCancel={(e) => {
        e.preventDefault();
        close(false);
      }}
      onClick={(e) => {
        // A click on the backdrop lands on the <dialog> element itself.
        if (e.target === e.currentTarget) close(false);
      }}
    >
      <Show when={pendingConfirm()}>
        {(p) => (
          <div class="dialog-body">
            <div class={["dialog-icon", { danger: p().danger }]}>
              <Icon name={p().icon ?? (p().danger ? "trash" : "sparkles")} size={24} />
            </div>
            <h2 class="dialog-title">{p().title}</h2>
            <Show when={p().message}>
              <p class="dialog-message">{p().message}</p>
            </Show>
            <div class="dialog-actions">
              <button class="btn btn-ghost" onClick={() => close(false)}>
                {p().cancelLabel ?? "Zrušit"}
              </button>
              <button
                class={["btn", p().danger ? "btn-danger-solid" : "btn-primary"]}
                onClick={() => close(true)}
                autofocus
              >
                {p().confirmLabel ?? "Potvrdit"}
              </button>
            </div>
          </div>
        )}
      </Show>
    </dialog>
  );
}

/* ------------------------------------------------------------------ Toasts */

type ToastKind = "info" | "success" | "error";
interface ToastItem {
  id: number;
  kind: ToastKind;
  text: string;
}

const [toasts, setToasts] = createSignal<ToastItem[]>([]);
let nextToast = 1;

export function toast(text: string, kind: ToastKind = "info") {
  const id = nextToast++;
  setToasts((t) => [...t, { id, kind, text }]);
  setTimeout(() => setToasts((t) => t.filter((x) => x.id !== id)), kind === "error" ? 6000 : 3500);
}

export function ToastHost() {
  const icon: Record<ToastKind, IconName> = { info: "sparkles", success: "check", error: "alert" };
  return (
    <div class="toasts" role="status" aria-live="polite">
      <For each={toasts()}>
        {(t) => (
          <div class={["toast", t.kind]}>
            <Icon name={icon[t.kind]} size={18} />
            <span>{t.text}</span>
          </div>
        )}
      </For>
    </div>
  );
}

/* ------------------------------------------------------------------ Dropdown menu */

export interface MenuItem {
  label: string;
  icon: IconName;
  onSelect: () => void;
  danger?: boolean;
  disabled?: boolean;
}

export function Menu(props: {
  items: MenuItem[];
  label: string;
  trigger?: JSX.Element;
  triggerClass?: string;
}) {
  const [open, setOpen] = createSignal(false);
  let root: HTMLDivElement | undefined;
  onSettled(() => {
    const onDoc = (e: Event) => {
      if (open() && root && !root.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("pointerdown", onDoc);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("pointerdown", onDoc);
      document.removeEventListener("keydown", onKey);
    };
  });
  return (
    <div class="menu" ref={(el) => (root = el)}>
      <button
        class={props.triggerClass ?? "icon-btn"}
        aria-label={props.label}
        aria-haspopup="menu"
        aria-expanded={open() ? "true" : "false"}
        onClick={() => setOpen((v) => !v)}
      >
        {props.trigger ?? <Icon name="more" />}
      </button>
      <Show when={open()}>
        <div class="menu-list" role="menu">
          <For each={props.items}>
            {(item) => (
              <button
                role="menuitem"
                class={["menu-item", { danger: item.danger }]}
                disabled={item.disabled}
                onClick={() => {
                  // Lands on its own, so the menu closes even when onSelect navigates or refetches.
                  onFlush(() => setOpen(false));
                  item.onSelect();
                }}
              >
                <Icon name={item.icon} size={18} />
                {item.label}
              </button>
            )}
          </For>
        </div>
      </Show>
    </div>
  );
}

/* ------------------------------------------------------------------ Small pieces */

export const LangPill: ParentComponent<{ lang: "cs" | "de" | "es"; size?: "sm" | "md" }> = (props) => (
  <span class={["lang-pill", props.lang, props.size ?? "md"]}>{props.children}</span>
);

export function Spinner(props: { size?: number }) {
  return <span class="spinner" style={{ width: `${props.size ?? 18}px`, height: `${props.size ?? 18}px` }} />;
}

/** Bursts of paper confetti over the page, for a good quiz result. */
export function Confetti() {
  let canvas: HTMLCanvasElement | undefined;
  onSettled(() => {
    if (!canvas || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const ctx = canvas.getContext("2d")!;
    const dpr = window.devicePixelRatio || 1;
    const resize = () => {
      canvas!.width = window.innerWidth * dpr;
      canvas!.height = window.innerHeight * dpr;
    };
    resize();
    const colors = ["#2a78d6", "#eb6834", "#f5c443", "#1baf7a", "#e87ba4", "#6250d6"];
    const parts = Array.from({ length: 140 }, () => ({
      x: window.innerWidth * (0.2 + Math.random() * 0.6),
      y: window.innerHeight * 0.35,
      vx: (Math.random() - 0.5) * 12,
      vy: -8 - Math.random() * 10,
      r: Math.random() * Math.PI,
      vr: (Math.random() - 0.5) * 0.3,
      w: 6 + Math.random() * 6,
      h: 8 + Math.random() * 8,
      c: colors[Math.floor(Math.random() * colors.length)],
    }));
    let frame = 0;
    let raf = 0;
    const tick = () => {
      frame++;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, window.innerWidth, window.innerHeight);
      for (const p of parts) {
        p.vy += 0.35;
        p.vx *= 0.99;
        p.x += p.vx;
        p.y += p.vy;
        p.r += p.vr;
        ctx.save();
        ctx.translate(p.x, p.y);
        ctx.rotate(p.r);
        ctx.globalAlpha = Math.max(0, 1 - frame / 160);
        ctx.fillStyle = p.c;
        ctx.fillRect(-p.w / 2, -p.h / 2, p.w, p.h * Math.abs(Math.cos(p.r * 2)));
        ctx.restore();
      }
      if (frame < 160) raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    window.addEventListener("resize", resize);
    return () => {
      cancelAnimationFrame(raf);
      window.removeEventListener("resize", resize);
    };
  });
  return <canvas class="confetti" ref={(el) => (canvas = el)} aria-hidden="true" />;
}
