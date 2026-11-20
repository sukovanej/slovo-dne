import { Loading, onSettled, Show, useContext, type ParentComponent } from "solid-js";
import { api } from "../api";
import { MeContext } from "../lib";
import { updateReady, watchForUpdates } from "../update";
import Icon from "./Icon";
import Logo from "./Logo";
import { DialogHost, Menu, ToastHost } from "./ui";

const Layout: ParentComponent = (props) => {
  const me = useContext(MeContext);
  onSettled(watchForUpdates);

  const logout = async () => {
    await api.logout();
    window.location.href = "/";
  };
  return (
    <div class="shell">
      <header class="topbar">
        <a href="/" class="brand">
          <Logo />
          Slovo dne
        </a>
        <Menu
          label="Účet"
          triggerClass={`avatar ${me.learning}`}
          trigger={<>{me.name.slice(0, 1)}</>}
          items={[{ label: `Odhlásit (${me.name})`, icon: "logout", onSelect: logout }]}
        />
      </header>
      <main class="page">
        <Loading
          fallback={
            <>
              <div class="skeleton" style={{ height: "56px", "min-height": "0" }} />
              <div class="skeleton" style={{ height: "260px" }} />
            </>
          }
        >
          {props.children}
        </Loading>
      </main>
      <nav class="dock" aria-label="Hlavní navigace">
        <a href="/">
          <Icon name="home" size={22} />
          Dnes
        </a>
        <a href="/slova">
          <Icon name="book" size={22} />
          Slova
        </a>
        <a href="/kviz">
          <Icon name="bolt" size={22} />
          Kvíz
        </a>
        <a href="/statistiky">
          <Icon name="chart" size={22} />
          Statistiky
        </a>
      </nav>
      <Show when={updateReady()}>
        <div class="update-bar" role="status">
          <Icon name="refresh" size={18} />
          <span>Je tu nová verze aplikace.</span>
          <button class="btn btn-sm" onClick={() => window.location.reload()}>
            Aktualizovat
          </button>
        </div>
      </Show>
      <DialogHost />
      <ToastHost />
    </div>
  );
};

export default Layout;
