import { createSignal } from "solid-js";
import { todayIso } from "./lib";

// iOS keeps an installed app suspended in memory for days. Opening it again resumes the old
// page, so a deploy only shows up after the app is killed. Vite puts a content hash in the
// entry bundle's file name, so comparing it with the one in a freshly fetched index.html
// tells us a new version is live. The server sends index.html with `no-cache`, so a reload
// always picks it up.

const BUNDLE = /src="(\/assets\/[^"]+\.js)"/;
/** Null under the Vite dev server, which serves /src/index.tsx and has its own reloading. */
const running = document
  .querySelector<HTMLScriptElement>('script[type="module"][src^="/assets/"]')
  ?.getAttribute("src");

const [updateReady, setUpdateReady] = createSignal(false);
export { updateReady };

async function checkForUpdate(): Promise<boolean> {
  if (!running || updateReady()) return updateReady();
  try {
    const res = await fetch("/", { cache: "no-store" });
    const latest = res.ok ? (await res.text()).match(BUNDLE)?.[1] : undefined;
    if (latest && latest !== running) setUpdateReady(true);
  } catch {
    // Offline or the server is restarting. Try again next time.
  }
  return updateReady();
}

const CHECK_EVERY = 30 * 60_000;
const MIN_GAP = 60_000;
/** Away this long, the user has no half-done work worth keeping, so reload without asking. */
const AUTO_RELOAD_AFTER = 10 * 60_000;

/** Reloads on a new day, and checks for a new deploy whenever the app comes back to the front. */
export function watchForUpdates(): () => void {
  const loadedOn = todayIso();
  let hiddenAt = 0;
  let lastCheck = Date.now();

  const check = async (away: number) => {
    if (Date.now() - lastCheck < MIN_GAP) return;
    lastCheck = Date.now();
    if ((await checkForUpdate()) && away >= AUTO_RELOAD_AFTER) window.location.reload();
  };

  const onChange = () => {
    if (document.visibilityState === "hidden") {
      hiddenAt ||= Date.now();
      return;
    }
    // "Today", the word of the day and the quiz all change at midnight.
    if (todayIso() !== loadedOn) return window.location.reload();
    const away = hiddenAt ? Date.now() - hiddenAt : 0;
    hiddenAt = 0;
    void check(away);
  };

  const timer = setInterval(() => {
    if (document.visibilityState === "visible") void check(0);
  }, CHECK_EVERY);
  document.addEventListener("visibilitychange", onChange);
  window.addEventListener("focus", onChange);
  window.addEventListener("pageshow", onChange);
  return () => {
    clearInterval(timer);
    document.removeEventListener("visibilitychange", onChange);
    window.removeEventListener("focus", onChange);
    window.removeEventListener("pageshow", onChange);
  };
}
