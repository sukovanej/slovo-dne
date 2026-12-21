import "@solidjs/diagnostics/vitest";
import { afterEach, beforeEach, vi } from "vitest";
import { TIMING_CODES } from "./timing";

const timing = new RegExp(`^\\[(${TIMING_CODES.join("|")})\\]`);

// jsdom lacks these; the app calls them at import time and on render.
vi.stubGlobal(
  "matchMedia",
  (query: string): MediaQueryList =>
    ({
      matches: false,
      media: query,
      onchange: null,
      addEventListener: () => {},
      removeEventListener: () => {},
      addListener: () => {},
      removeListener: () => {},
      dispatchEvent: () => false,
    }) as MediaQueryList,
);
vi.stubGlobal(
  "ResizeObserver",
  class {
    observe() {}
    unobserve() {}
    disconnect() {}
  },
);

// Solid's dev build reports reactivity mistakes with console.warn and console.error.
// A test that triggers one fails, even when the page still renders.
let logged: string[] = [];

beforeEach(() => {
  logged = [];
  for (const level of ["warn", "error"] as const) {
    vi.spyOn(console, level).mockImplementation((...args: unknown[]) => {
      if (timing.test(String(args[0]))) return;
      logged.push(`console.${level}: ${args.map(String).join(" ")}`);
    });
  }
});

afterEach(() => {
  vi.restoreAllMocks();
  if (logged.length) throw new Error(`The test logged:\n${logged.join("\n")}`);
});
