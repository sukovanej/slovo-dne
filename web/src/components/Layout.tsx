import { Loading, onSettled, useContext, type ParentComponent } from "solid-js";
import { api } from "../api";
import { MeContext, todayIso } from "../lib";
import Icon from "./Icon";
import Logo from "./Logo";
import { DialogHost, Menu, ToastHost } from "./ui";

const Layout: ParentComponent = (props) => {
  const me = useContext(MeContext);
  // An installed app can sit in the background overnight. When it comes back on a new day,
  // reload so "today", the word of the day and the quiz are fresh.
  onSettled(() => {
    const loadedOn = todayIso();
    const onVisible = () => {
      if (document.visibilityState === "visible" && todayIso() !== loadedOn) window.location.reload();
    };
    document.addEventListener("visibilitychange", onVisible);
    window.addEventListener("focus", onVisible);
    return () => {
      document.removeEventListener("visibilitychange", onVisible);
      window.removeEventListener("focus", onVisible);
    };
  });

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
      <DialogHost />
      <ToastHost />
    </div>
  );
};

export default Layout;
