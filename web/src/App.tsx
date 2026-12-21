import { createMemo, Errored, Loading, Show } from "solid-js";
import { api, ApiError } from "./api";
import { Router } from "./router";
import { MeContext } from "./lib";
import Layout from "./components/Layout";
import Login from "./pages/Login";
import Logo from "./components/Logo";

export default function App() {
  const me = createMemo(() =>
    api.me().catch((e) => {
      if (e instanceof ApiError && e.status === 401) return null;
      throw e;
    }),
  );
  return (
    <Errored
      fallback={(err, reset) => (
        <main class="page">
          <p class="alert">{String(err())}</p>
          <button class="btn" onClick={reset}>
            Zkusit znovu
          </button>
        </main>
      )}
    >
      <Loading fallback={<div class="splash"><Logo size={56} /></div>}>
        {/* Keyed: pages read the context once, so a different user rebuilds the tree. */}
        <Show when={me()} keyed fallback={<Login />}>
          {(m) => (
            <MeContext value={m}>
              <Router>{(props) => <Layout>{props.children}</Layout>}</Router>
            </MeContext>
          )}
        </Show>
      </Loading>
    </Errored>
  );
}
