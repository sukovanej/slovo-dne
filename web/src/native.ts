// Browser habits that give a web page away on a phone. CSS (touch-action,
// user-select) covers most of it; these are the gaps it can't reach.

// iOS ignores user-scalable=no, so cancel the pinch gesture itself.
for (const type of ["gesturestart", "gesturechange"]) {
  document.addEventListener(type, (e) => e.preventDefault(), { passive: false });
}

// iOS Safari only shows :active press states once a touchstart listener exists.
document.addEventListener("touchstart", () => {}, { passive: true });

// Long press on a link or image opens the browser's menu on Android.
if (matchMedia("(pointer: coarse), (display-mode: standalone)").matches) {
  document.addEventListener("contextmenu", (e) => {
    if (!(e.target instanceof Element && e.target.closest("input, textarea, [contenteditable]"))) {
      e.preventDefault();
    }
  });
}
