import { createRouter, int } from "@solidjs/router";
import Home from "./pages/Home";
import Words from "./pages/Words";
import AddWord from "./pages/AddWord";
import WordDetail from "./pages/WordDetail";
import Quiz from "./pages/Quiz";
import Stats from "./pages/Stats";

export const Router = createRouter({
  routes: [
    { path: "/", component: Home },
    { path: "/slova", component: Words },
    { path: "/slova/nove", component: AddWord },
    { path: "/slova/:id", component: WordDetail, matchFilters: { id: int } },
    { path: "/kviz", component: Quiz },
    { path: "/statistiky", component: Stats },
    { path: "*404", component: Home },
  ],
});
