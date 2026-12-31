import { listen } from "@tauri-apps/api/event";
import { glyph, peek, sorter, by, type Glyph } from "./kit";
import { jobsBox, jobsButton, watchJobs } from "./cloud";
import { attempt, call, confirm, h, loadLang, num, say, setHome, size, t, toast } from "./lib";
import { accessPage, guideWindow } from "./access";
import { homePage, changesPage } from "./home";
import { agentsPage, appsPage, cleanPage, foldersPage, reposPage } from "./lists";
import { mapPage } from "./map";
import { searchPage } from "./search";
import { settingsPage } from "./settings";
import { header, main, now, setRouter, show, type Page, type Settings, type Status } from "./shell";
import { dupesPage, journalPage } from "./tools";
import appIcon from "../../src-tauri/icons/128x128@2x.png";

const PAGES = ["home", "changes", "map", "search", "clean", "agents", "apps", "repos", "folders", "settings"] as const;
type Name = (typeof PAGES)[number] | "dupes" | "journal" | "access";
const back = (title: string, hint: string, tools: Node[] = []) => header(title, hint, tools, () => show("clean"));
const DRAW: Record<Name, (at: string) => Page> = {
  home: homePage, changes: changesPage, map: () => mapPage(main, now.st.home, () => now.st.full_access), search: searchPage, clean: cleanPage, agents: agentsPage, apps: appsPage,
  repos: reposPage, folders: foldersPage, settings: (at) => settingsPage(relabel, at), access: accessPage,
  dupes: () => dupesPage(main, (tools) => back(t("dupes.title"), t("dupes.hint"), tools)), journal: () => journalPage(main, (tools) => back(t("journal.title"), t("hint.journal"), tools)),
};

const app = document.getElementById("app")!;
const nav = h("nav", { class: "nav" });
const foot = h("div", { class: "foot" });
const bin = h("button", { class: "bin", onclick: () => void openTrash() });
let page: Page | undefined;

/** Адрес страницы: имя и, через черту, место на ней. */
setRouter((to) => {
  page?.close?.();
  const [want, at = ""] = to.split("/");
  const name = (want in DRAW ? want : "home") as Name;
  const here = name === "dupes" || name === "journal" ? "clean" : name === "access" ? "settings" : name;
  // Первые четыре раздела про весь диск, следующие про отдельные вещи на нём.
  nav.replaceChildren(...PAGES.map((p) => h("button", { class: [p === here && "on", (p === "agents" || p === "settings") && "first"].filter(Boolean).join(" "), "aria-current": p === here ? "page" : undefined, onclick: () => show(p) }, glyph(p as Glyph), t("nav." + p))));
  main.className = "p-" + name;
  main.scrollTop = 0;
  main.replaceChildren();
  if (!now.st.ready && name !== "settings" && name !== "access") {
    main.append(h("div", { class: "wait" }, h("h1", null, t("scan.first")), h("p", { class: "muted" }, t("scan.hint")), h("div", { class: "track" }, h("i", { id: "bar" })), h("p", { class: "muted small", id: "count" })));
    page = { refresh: () => now.st.ready && show(to) };
    return;
  }
  page = DRAW[name](at);
});
async function relabel(lang: string) {
  await loadLang(lang);
  show("settings");
  footer();
}

function footer(files?: number) {
  bin.replaceChildren(glyph("trash"), h("span", null, t("junk.trash")), 
    // Слова «Нет доступа» на многих языках длиннее места в строке, поэтому здесь замок с подсказкой.
    h("b", { class: "n" }, now.st.trash === null ? h("span", { role: "img", title: t("map.denied"), "aria-label": t("map.denied") }, glyph("lock")) : size(now.st.trash)));
  foot.replaceChildren(...(now.st.scanning || files !== undefined ? [t("scan.now", { n: num(files ?? 0) })] : [t("scan.files", { n: num(now.st.files) })]));
}
async function update() {
  now.st = await call<Status>("status");
  setHome(now.st.home);
  footer();
}

/** Корзина: что в ней лежит, и очистка после подтверждения. */
async function openTrash() {
  if (now.st.trash === null) {
    if (await confirm(t("junk.trash"), h("p", null, t("trash.no_access")), t("access.open"))) show("access");
    return;
  }
  const list = await attempt(() => call<{ name: string; ino: number; size: number }[]>("trash_list"));
  if (!list) return;
  if (!list.length) return toast(t("trash.empty"));
  const total = size(list.reduce((a, i) => a + i.size, 0));
  const rows = h("div");
  const draw = (): void => rows.replaceChildren(h("ul", { class: "going" }, order.sort(list).slice(0, 100).map((i) => h("li", null, h("bdi", null, i.name), h("b", null, size(i.size))))));
  const order = sorter<(typeof list)[number]>("trash", { size: by.size, name: by.name((i) => i.name) }, draw);
  draw();
  const ok = await confirm(t("trash.title", { size: total }), [
    h("p", { class: "muted" }, t("trash.note")),
    h("div", { class: "row between" }, order.el, h("button", { onclick: () => attempt(() => call("reveal", { path: now.st.home + "/.Trash/" + list[0].name })) }, t("ui.reveal"))),
    rows, list.length > 100 && h("p", { class: "muted" }, t("trash.more", { n: num(list.length - 100) })),
  ], t("trash.do"), true);
  if (!ok) return;
  bin.disabled = true;
  const left = await attempt(() => call<number>("trash_empty", { seen: list.map((i) => [i.name, i.ino]) }));
  bin.disabled = false;
  if (left === undefined) return;
  toast(left ? t("trash.left", { n: num(left) }) : t("clean.done_forever", { size: total }), left > 0);
  await update();
  void page?.refresh();
}

async function start() {
  
  // Прозрачный край есть только у настоящего окна программы.
  if (location.protocol === "tauri:") document.documentElement.classList.add("native");
  await loadLang((await call<Settings>("settings")).lang_now);
  if (location.hash.startsWith("#helper")) return guideWindow(app, appIcon);
  await update();
  app.replaceChildren(h("div", { class: "rail" }, h("div", { class: "lights", "data-tauri-drag-region": true }), nav, h("div", { class: "bins" }, jobsButton, bin), foot), main, jobsBox);
  await watchJobs();
  show(location.hash.slice(1));
  let last = 0, timer = 0;
  // Обновления приходят пачками: страницу перерисовываем не чаще раза в три секунды.
  const changed = () => {
    clearTimeout(timer);
    timer = window.setTimeout(async () => {
      last = Date.now();
      await update();
      if (!document.querySelector("dialog[open]")) await page?.refresh();
    }, Math.max(50, 3000 - (Date.now() - last)));
  };
  // Строка под курсором: над ней пробел открывает быстрый просмотр, как в Finder.
  let over: string | undefined;
  document.addEventListener("mousemove", (e) => (over = (e.target as Element).closest?.<HTMLElement>("[data-path]")?.dataset.path));
  document.addEventListener("keydown", (e) => {
    const on = document.activeElement;
    if (e.key === " " && over && !document.querySelector("dialog[open]") && !on?.matches("input, select, textarea, button, summary, canvas")) {
      e.preventDefault();
      void peek(over);
    }
    if (e.key.toLowerCase() === "f" && e.metaKey && !document.querySelector("dialog[open]")) {
      e.preventDefault();
      const here = main.querySelector<HTMLInputElement>("input[type=search]");
      if (here) here.select(); else show("search");
    }
  });
  await listen("changed", changed);
  await listen("alerts", changed);
  await listen<string>("page", (e) => show(e.payload));
  await listen<boolean>("scan", (e) => { now.st.scanning = e.payload; footer(); });
  await listen<[number, number]>("progress", (e) => {
    const [files, bytes] = e.payload;
    footer(files);
    const c = document.getElementById("count"), b = document.getElementById("bar");
    if (c) c.textContent = `${t("scan.now", { n: num(files) })} · ${size(bytes)}`;
    if (b) b.style.width = Math.min(98, (bytes / (now.st.disk.used || 1)) * 100) + "%";
  });
  await listen<[number, number, string]>("cleaning", (e) => {
    const p = document.querySelector(".action p");
    if (p) p.textContent = t("clean.progress", { i: num(e.payload[0]), n: num(e.payload[1]) });
  });
}
const log = (text: string) => void call("ui_log", { text }).catch(() => {});
// Про ResizeObserver браузер предупреждает и тогда, когда всё в порядке.
window.addEventListener("error", (e) => !e.message.startsWith("ResizeObserver") && log(`${e.message} ${e.filename}:${e.lineno}`));
window.addEventListener("unhandledrejection", (e) => log(say(e.reason)));
start().then(() => log(`готово: ${document.querySelectorAll("main *").length}`)).catch((e) => app.append(h("p", null, say(e))));
