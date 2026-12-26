import { offload } from "./cloud";
import { dupesPage, journalPage } from "./tools";
import { updateNotice, updateRow } from "./update";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { LANGS, ago, attempt, base_name, call, confirm, date, delta, h, loadLang, num, path, s, say, setHome, size, t, toast, type Msg } from "./lib";
import { kindsBar, lineChart, spark, type Outside, type Point, type Share } from "./charts";
import { goTo, mapPage } from "./map";
import { slicePanel } from "./slice";
import appIcon from "../../src-tauri/icons/128x128@2x.png";

type Status = { disk: { total: number; free: number; used: number }; files: number; outside: Outside; scanned_at: number; scanning: boolean; ready: boolean; full_access: boolean; home: string; reclaim: number; trash: number | null; forecast: { state: "early"; days: number } | { state: "steady" } | { state: "full"; days: number; per_day: number } };
type Changes = { since: number; before: number | null; now: number; grown: Growth[]; shrunk: Growth[] };
type Auto = { on: boolean; days: number; free_gb: number };
type Item = { path: string; title: string; kind: string; size: number; mtime: number; level: "safe" | "review" | "blocked"; what: Msg; why: Msg[]; branch: string | null; picked: boolean; done: boolean; busy: string | null };
type Agent = { id: string; name: string; path: string; size: number; parts: { kind: string; size: number }[]; worktrees: [string, number][]; projects: { path: string; project: string | null; name: string; size: number; mtime: number }[]; day_ago: number | null; points: Point[] };
type App = { path: string; name: string; id: string; size: number; data: number; running: boolean };
type Piece = { path: string; size: number; data: boolean };
type Growth = { path: string; before: number; now: number; repo: boolean; causes: { name: string; size: number; kind: string | null }[] };
type Repo = { path: string; name: string; size: number; git: number; deps: number; build: number; mtime: number; worktree: boolean; stack: string[] };
type Folder = { path: string; size: number | null; day_ago: number | null; rule: FolderRule | null; points: Point[] };
type Settings = { lang: string; lang_now: string; notify: boolean; tray_title: boolean; rule: Rule; quiet: { path: string; until: number }[]; auto: Auto; update: boolean; login: boolean };
type Rule = { gb: number; percent: number; both: boolean; hours: number };
type FolderRule = ({ mode: "own" } & Rule) | { mode: "off" };
type Outcome = { path: string; size: number; error: Msg | null };
type Page = { refresh: () => unknown; close?: () => void };

const PAGES = ["home", "changes", "map", "clean", "agents", "repos", "folders", "apps", "settings"] as const;
/** Открываются из «Очистки», в меню их нет. */
const INNER = ["dupes", "journal"] as const;
type Name = (typeof PAGES)[number] | (typeof INNER)[number];
const ICONS: Record<(typeof PAGES)[number], string> = {
  home: "M3 14a9 9 0 1 1 18 0M12 14l4-5M3 18h18",
  changes: "M7 20V5M3 9l4-4 4 4M17 4v15M13 15l4 4 4-4",
  map: "M3 4h11v16H3zM14 4h7v7h-7zM14 11h7v9h-7z",
  clean: "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5",
  agents: "M5 8h14v11H5zM12 8V4M9 13v2M15 13v2M2 12v4M22 12v4",
  apps: "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM14 14l5 5M19 14l-5 5",
  repos: "M6 4v12M6 16a2 2 0 1 0 0 4 2 2 0 0 0 0-4M18 4a2 2 0 1 0 0 4 2 2 0 0 0 0-4M18 8c0 5-12 3-12 8",
  folders: "M3 6h6l2 2h10v11H3zM8 15l3-3 2 2 4-4",
  settings: "M4 7h9M17 7h3M4 17h3M11 17h9M15 5v4M9 15v4",
};

const app = document.getElementById("app")!;
const main = h("main");
const nav = h("nav", { class: "nav" });
const foot = h("div", { class: "foot" });
const bin = h("button", { class: "bin", onclick: () => void openTrash() });
let name: Name = "home";
let page: Page | undefined;
let st: Status;
const chosen = new Map<string, boolean>();
let days = 7;

function icon(d: string) {
  return s("svg", { viewBox: "0 0 24 24", class: "ico", "aria-hidden": "true" }, s("path", { d }));
}
function show(n: string) {
  page?.close?.();
  name = ([...PAGES, ...INNER] as string[]).includes(n) ? (n as Name) : "home";
  const at = (INNER as readonly string[]).includes(name) ? "clean" : name;
  nav.replaceChildren(...PAGES.map((p) => h("button", { class: p === at ? "on" : "", "aria-current": p === at ? "page" : undefined, onclick: () => show(p) }, icon(ICONS[p]), t("nav." + p))));
  main.className = "p-" + name;
  main.replaceChildren();
  if (!st.ready && name !== "settings") {
    main.append(waiting());
    page = { refresh: () => st.ready && show(name) };
    return;
  }
  const back = (title: string) => header(title, h("button", { onclick: () => show("clean") }, t("ui.back")));
  page = { home: homePage, changes: changesPage, dupes: () => dupesPage(main, back(t("dupes.title"))), journal: () => journalPage(main, back(t("journal.title"))), map: () => mapPage(main, st.home, () => st.full_access), clean: cleanPage, agents: agentsPage, apps: appsPage, repos: reposPage, folders: foldersPage, settings: settingsPage }[name]();
}
function waiting() {
  return h("div", { class: "wait" }, h("h1", null, t("scan.first")), h("p", { class: "muted", id: "count" }, t("scan.hint")), h("div", { class: "track" }, h("i", { id: "bar" })));
}
const header = (title: string, ...extra: (Node | false)[]) =>
  h("header", { class: "top", "data-tauri-drag-region": true }, h("h1", { "data-tauri-drag-region": true }, title), ...extra);
const toMap = (p: string) => { goTo(p); show("map"); };
function seg(values: number[], now: number, label: (v: number) => string, pick: (v: number) => void) {
  const e = h("div", { class: "seg", role: "group" });
  const draw = (v: number) => e.replaceChildren(...values.map((x) => h("button", { "aria-pressed": String(x === v), onclick: () => { draw(x); pick(x); } }, label(x))));
  draw(now);
  return e;
}
const period = (d: number) => t(d === 1 ? "period.d1" : d === 7 ? "period.d7" : d === 30 ? "period.d30" : "period.d365");
const cause = (c: Growth["causes"][number]) => h("li", null, h("bdi", null, c.name), c.kind ? ` (${t("kind." + c.kind)})` : "", " ", h("b", null, "+" + size(c.size)));

function growthRow(g: Growth, when?: string) {
  return h("li", null, h("button", { class: "grow", onclick: () => toMap(g.path) },
    h("span", null, h("b", null, h("bdi", null, base_name(g.path))), " ", path(g.path)),
    h("span", { class: "n" }, `${size(g.before)} → ${size(g.now)}`), h("b", { class: "n up" }, "+" + size(g.now - g.before)),
    (g.causes.length > 0 || when) && h("ul", { class: "causes" }, when && h("li", null, when), g.causes.map(cause))));
}

/** Прогноз показываем вместе с темпом, а если замеров мало, так и говорим. */
function forecast() {
  const f = st.forecast;
  if (f.state === "early") return t("home.forecast_early", { n: num(f.days) });
  if (f.state === "steady") return t("home.forecast_steady");
  const text = `${t("home.days_left", { n: num(f.days) })} (${t("home.per_day", { size: size(f.per_day) })})`;
  return f.days <= 14 ? h("b", { class: "warn" }, text) : text;
}

let span = 1;
/** Что изменилось с выбранного дня: рост с причинами и то, что освободилось. */
function changesPage(): Page {
  const body = h("div", { class: "scroll" });
  main.append(header(t("nav.changes"), seg([1, 7, 30], span, period, (d) => { span = d; void refresh(); })), body);
  const refresh = async () => {
    const c = await call<Changes>("changes", { days: span });
    const y = body.scrollTop;
    if (!c.since) return body.replaceChildren(h("p", { class: "muted empty" }, t("changes.early")));
    const less = (g: Growth) => h("li", null, h("button", { class: "grow", onclick: () => toMap(g.now ? g.path : g.path.slice(0, g.path.lastIndexOf("/")) || "/") },
      h("span", null, h("b", null, h("bdi", null, base_name(g.path))), " ", path(g.path)), h("span", { class: "n" }, `${size(g.before)} → ${size(g.now)}`), h("b", { class: "n" }, "−" + size(g.before - g.now))));
    body.replaceChildren(
      h("div", { class: "hero" }, h("div", null, h("div", { class: "big" }, c.before === null ? size(c.now) : delta(c.now - c.before)),
        h("p", { class: "muted" }, c.before !== null && t("changes.used", { before: size(c.before), now: size(c.now) }), c.before !== null && " · ", t("home.since", { date: date(c.since, { day: "numeric", month: "short", hour: "numeric", minute: "2-digit" }) })))),
      h("h2", null, t("home.grown")), c.grown.length ? h("ul", { class: "rows" }, c.grown.map((g) => growthRow(g))) : h("p", { class: "muted" }, t("home.grown_empty")),
      h("h2", { class: "gap" }, t("changes.shrunk")), c.shrunk.length ? h("ul", { class: "rows" }, c.shrunk.map(less)) : h("p", { class: "muted" }, t("home.grown_empty")));
    body.scrollTop = y;
  };
  void refresh();
  return { refresh };
}

function homePage(): Page {
  const hero = h("section"), detail = h("section"), chart = h("section"), grown = h("section"), finds = h("section", { class: "finds" });
  main.append(header(t("nav.home")), hero, detail, finds, h("div", { class: "cols" }, chart, grown));
  let kinds: Share[] = [];
  let items: Item[] = [];
  let part = "";
  const drawPart = slicePanel<Item>(detail, {
    map: toMap,
    safe: (p) => items.filter((i) => i.level === "safe" && !i.busy && (i.kind !== "worktree" || i.done) && (i.path === p || i.path.startsWith(p + "/"))),
    sum,
    clean: async (v) => { if (await cleanItems(v, false)) void refresh(); },
  }, () => pick(part));
  const showPart = () => attempt(() => drawPart(part, { outside: st.outside, free: st.disk.free, access: st.full_access }));
  /** Повторное нажатие на тот же цвет закрывает подробности. */
  const pick = (key: string) => { part = part === key ? "" : key; drawHero(); void showPart(); };
  main.onkeydown = (e) => { if (e.key === "Escape" && part && !document.querySelector("dialog[open]")) pick(part); };
  const drawHero = () => {
    const d = st.disk;
    const held = (document.activeElement as HTMLElement | null)?.dataset?.part;
    hero.replaceChildren(
      h("div", { class: "hero" },
        h("div", null, h("div", { class: "big" }, size(d.free)), h("p", { class: "muted" }, t("home.free_of", { total: size(d.total) }),
          " · ", forecast())),
        h("div", { class: "reclaim" }, h("div", null, h("b", null, size(st.reclaim)), h("p", { class: "muted" }, t("home.reclaim"))),
          h("button", { onclick: () => show("clean") }, t("home.review")),
          h("button", { class: "primary", disabled: !st.reclaim, onclick: async () => { const v = (await call<Item[]>("junk")).filter((i) => i.picked && i.level === "safe" && !i.busy); if (v.length && await cleanItems(v, false)) void refresh(); } }, t("home.clean_now")))),
      kindsBar(kinds, st.outside, d.free, false, { on: part, go: pick }),
      updateNotice(),
      !st.full_access && h("div", { class: "notice" }, h("p", null, h("b", null, t("access.title")), " ", t("access.text")),
        h("button", { onclick: () => call("open_access_settings") }, t("access.open"))) || "");
    if (held) hero.querySelector<HTMLElement>(`[data-part="${held}"]`)?.focus();
  };
  /** Самое крупное из того, с чем можно что-то сделать прямо сейчас. */
  const drawFinds = async () => {
    let big: Item[];
    [items, big] = await Promise.all([call<Item[]>("junk"), call<Item[]>("big_files")]);
    type Find = { size: number; name: Node | string; note: Node | string; does: [string, () => unknown][] };
    const list: Find[] = [];
    for (const k of ORDER) {
      const v = items.filter((i) => i.kind === k && i.level === "safe" && !i.busy);
      if (!v.length) continue;
      const look: Find["does"][number] = [t("home.review"), () => show("clean")];
      // Worktrees и Корзину одним нажатием не чистим: сначала человек смотрит список.
      const over = k === "worktree" ? v.filter((i) => i.done) : [];
      if (over.length) {
        list.push({ size: sum(over), name: t("find.done_trees"), note: t("find.items", { n: num(over.length) }), does: [look, [t("home.clean_now"), async () => { if (await cleanItems(over, false)) void refresh(); }]] });
        continue;
      }
      const quick = k !== "worktree" && k !== "trash" && k !== "backup";
      list.push({ size: sum(v), name: t("junk." + k), note: t("find.items", { n: num(v.length) }), does: quick ? [look, [t("home.clean_now"), async () => { if (await cleanItems(v, false)) void refresh(); }]] : [look] });
    }
    for (const i of big.slice(0, 2)) list.push({ size: i.size, name: h("bdi", null, i.title), note: path(i.path), does: [[t("cloud.send"), () => offload(i.path, i.size)], [t("ui.reveal"), () => attempt(() => call("reveal", { path: i.path }))]] });
    list.sort((a, b) => b.size - a.size);
    finds.replaceChildren(...(list.length ? [h("h2", null, t("home.findings")), h("p", { class: "muted small" }, t("home.findings_hint")), h("ul", { class: "rows" }, list.slice(0, 6).map((f) =>
      h("li", { class: "find" }, h("div", null, h("b", null, f.name), " ", h("span", { class: "muted" }, f.note)), h("b", { class: "n" }, size(f.size)),
        h("div", { class: "row end" }, f.does.map(([label, go]) => h("button", { onclick: go }, label))))))] : []));
  };
  const drawChart = async () => {
    const pts = await call<Point[]>("history", { key: "disk", days });
    chart.replaceChildren(h("div", { class: "row head" }, h("h2", null, t("home.history")), seg([1, 7, 30, 365], days, period, (d) => { days = d; void drawChart(); void drawGrown(); })), lineChart(pts, t("home.history"), 230));
  };
  /** Рост и уведомления о нём одним списком: у каждой папки один нынешний размер. */
  const drawGrown = async () => {
    const [[since, list], told, set] = await Promise.all([
      call<[number, Growth[]]>("growth", { days: Math.min(days, 35) }), call<[number, { growth: Growth }][]>("alerts"), call<Settings>("settings")]);
    const quiet = new Set(set.quiet.map((q) => q.path));
    const inside = (a: string, b: string) => a === b || a.startsWith(b + "/");
    type Row = { g: Growth; alert?: [number, string] };
    const rows: Row[] = list.map((g) => ({ g }));
    for (const [ts, { growth: g }] of told) {
      const same = rows.find((r) => inside(g.path, r.g.path) || inside(r.g.path, g.path));
      if (same) same.alert ??= [ts, g.path];
      // Папка со своим правилом могла не попасть в общее сравнение. Уже уменьшившуюся не показываем.
      else if (ts > Date.now() / 1000 - days * 86400 && g.now - g.before > 3e8) rows.push({ g, alert: [ts, g.path] });
    }
    rows.sort((a, b) => b.g.now - b.g.before - (a.g.now - a.g.before));
    grown.replaceChildren(h("h2", null, t("home.grown")),
      h("p", { class: "muted small" }, since ? t("home.since", { date: date(since, { day: "numeric", month: "short", hour: "numeric", minute: "2-digit" }) }) : ""),
      rows.length ? h("ul", { class: "rows alert" }, rows.slice(0, 8).map(({ g, alert }) => {
        const row = growthRow(g, alert && t("home.told", { ago: ago(alert[0]) }));
        const hush = (n: number) => async () => { await attempt(() => call("set_quiet", { path: alert![1], days: n })); void drawGrown(); };
        if (alert) row.append(quiet.has(alert[1]) ? h("p", { class: "muted small" }, t("rule.quiet")) : h("div", { class: "row" }, h("button", { class: "link", onclick: hush(7) }, t("rule.pause")), h("button", { class: "link", onclick: hush(0) }, t("rule.exclude"))));
        return row;
      })) : h("p", { class: "muted" }, t("home.grown_empty")));
  };
  const refresh = async () => {
    kinds = (await call<{ kinds: Share[] }>("inside", { path: "/" }).catch(() => ({ kinds: [] }))).kinds;
    // Пока человек читает подсказку на полоске, её не перерисовываем.
    if (!hero.querySelector(".tip:not([hidden])")) drawHero();
    await Promise.all([drawFinds(), drawChart(), drawGrown()]);
    if (part) await showPart();
  };
  drawHero();
  void refresh();
  return { refresh, close: () => (main.onkeydown = null) };
}

const ORDER = ["artifact", "app_cache", "dev_cache", "xcode", "worktree", "logs", "download", "backup", "agent_history", "trash"];
/** Сумма без двойного счёта вложенных папок. */
const sum = (v: Item[]) => {
  const set = new Set(v.map((i) => i.path));
  return v.filter((i) => { for (let p = i.path, c; (c = p.lastIndexOf("/")) > 0; ) { p = p.slice(0, c); if (set.has(p)) return false; } return true; })
    .reduce((a, i) => a + i.size, 0);
};

/** Показывает, что именно уйдёт, спрашивает и удаляет. Возвращает удалённые пути. */
async function cleanItems(on: Item[], forever: boolean, busy?: (on: boolean) => void): Promise<string[] | undefined> {
  const risky = on.filter((i) => i.level === "review");
  const rest = on.filter((i) => i.level !== "review").sort((a, b) => b.size - a.size);
  const ok = await confirm(t(forever ? "clean.forever_title" : "clean.trash_title", { size: size(sum(on)) }), [
    h("p", null, t(forever ? "clean.forever_note" : "clean.trash_note", { size: size(sum(on)) })),
    risky.length > 0 && [h("p", null, h("b", null, t("clean.risky", { n: num(risky.length) }))), h("ul", { class: "risky" }, risky.map((i) => h("li", null, h("bdi", null, i.title), ": ", i.why.map(say).join(". "))))],
    rest.length > 0 && h("ul", { class: "going" }, rest.map((i) => h("li", null, h("span", null, h("bdi", null, i.title), " ", path(i.path)), h("b", { class: "n" }, size(i.size))))),
  ], t(forever ? "clean.forever" : "ui.trash"), forever);
  if (!ok) return;
  busy?.(true);
  const out = await attempt(() => call<Outcome[]>("clean", { paths: on.map((i) => i.path), forever }));
  busy?.(false);
  if (!out) return;
  const good = out.filter((o) => !o.error), bad = out.filter((o) => o.error);
  good.forEach((o) => chosen.delete(o.path));
  if (good.length) toast(t(forever ? "clean.done_forever" : "clean.done_trash", { size: size(good.reduce((a, o) => a + o.size, 0)) }));
  if (bad.length) await confirm(t("clean.failed", { n: num(bad.length) }), h("ul", { class: "risky" }, bad.slice(0, 20).map((o) => h("li", null, path(o.path), ": ", say(o.error)))), "OK");
  return good.map((o) => o.path);
}

function cleanPage(): Page {
  const body = h("div", { class: "scroll" }), bar = h("footer", { class: "action" });
  main.append(header(t("nav.clean"), h("div", { class: "row" }, h("button", { onclick: () => show("dupes") }, t("dupes.title")), h("button", { onclick: () => show("journal") }, t("journal.title")))), body, bar);
  let items: Item[] = [];
  let big: Item[] = [];
  const isOn = (i: Item) => i.level !== "blocked" && !i.busy && (chosen.get(i.path) ?? i.picked);
  const why = (i: Item) => [i.branch && h("code", null, i.branch), i.branch && " ", i.why.map(say).join(". ") + (i.why.length ? "." : "")];
  const drawBar = () => {
    const on = items.filter(isOn);
    bar.replaceChildren(h("p", null, h("b", null, size(sum(on))), " ", h("span", { class: "muted" }, t("clean.selected", { n: num(on.length) }))),
      h("button", { class: "danger ghost", disabled: !on.length, onclick: () => run(true) }, t("clean.forever")),
      h("button", { class: "primary", disabled: !on.length, onclick: () => run(false) }, t("ui.trash")));
  };
  /** Одной кнопкой: только законченные worktrees. */
  const tidyTrees = (v: Item[]) => {
    const over = v.filter((i) => i.done && !i.busy);
    return over.length > 0 && h("div", { class: "notice" }, h("p", null, h("b", null, t("find.done_trees")), " ", t("clean.trees_hint")),
      h("button", { class: "primary", onclick: async () => { if (await cleanItems(over, false)) void refresh(); } }, t("clean.trees", { n: num(over.length), size: size(sum(over)) })));
  };
  const closed = new Set<string>();
  const draw = () => {
    const y = body.scrollTop;
    const groups = ORDER.map((k) => [k, items.filter((i) => i.kind === k)] as const).filter((g) => g[1].length);
    body.replaceChildren(
      !groups.length ? h("p", { class: "muted empty" }, t("clean.empty")) : "",
      ...groups.map(([k, v]) => {
        const free = v.filter((i) => i.level !== "blocked" && !i.busy);
        const on = free.filter(isOn).length;
        const all = h("input", { type: "checkbox", "aria-label": t("junk." + k), checked: on > 0 && on === free.length, onchange: (e: Event) => { free.forEach((i) => chosen.set(i.path, (e.target as HTMLInputElement).checked)); draw(); } });
        all.indeterminate = on > 0 && on < free.length;
        return h("details", { open: !closed.has(k), ontoggle: (e: Event) => { (e.target as HTMLDetailsElement).open ? closed.delete(k) : closed.add(k); } },
          h("summary", null, all, h("h2", null, t("junk." + k)), h("span", { class: "muted" }, t("junk." + k + "_hint")), h("b", { class: "n" }, size(sum(v)))),
          k === "worktree" && tidyTrees(v),
          h("ul", { class: "items" }, v.map((i) => h("li", { class: i.busy ? "busy" : i.level },
            h("input", { type: "checkbox", "aria-label": i.title, disabled: i.level === "blocked" || !!i.busy, checked: isOn(i), onchange: (e: Event) => { chosen.set(i.path, (e.target as HTMLInputElement).checked); draw(); } }),
            h("div", null, h("b", null, h("bdi", null, i.title)), " ", h("p", null, say(i.what), ". ", h("span", { class: "muted" }, why(i))), path(i.path)),
            i.busy ? h("span", { class: "tag" }, t("busy.close", { name: i.busy })) : h("span", { class: "tag " + i.level }, t("level." + i.level)),
            h("span", { class: "muted n" }, ago(i.mtime)), h("b", { class: "n" }, size(i.size)),
            h("button", { class: "link", onclick: () => attempt(() => call("reveal", { path: i.path })) }, t("ui.reveal"))))));
      }),
      big.length ? h("details", { open: !closed.has("big"), ontoggle: (e: Event) => { (e.target as HTMLDetailsElement).open ? closed.delete("big") : closed.add("big"); } },
        h("summary", null, h("h2", null, t("junk.big_file")), h("span", { class: "muted" }, t("junk.big_file_hint")), h("b", { class: "n" }, size(big.reduce((a, i) => a + i.size, 0)))),
        h("ul", { class: "items" }, big.map((i) => h("li", null, h("span"), h("div", null, h("b", null, h("bdi", null, i.title)), h("p", null, say(i.what), ". ", h("span", { class: "muted" }, i.why.map(say).join(". "))), path(i.path)), h("span"),
          h("span", { class: "muted n" }, ago(i.mtime)), h("b", { class: "n" }, size(i.size)),
          h("span", { class: "row end" }, h("button", { class: "link", onclick: () => offload(i.path, i.size) }, t("cloud.send")), h("button", { class: "link", onclick: () => attempt(() => call("reveal", { path: i.path })) }, t("ui.reveal"))))))) : "");
    body.scrollTop = y;
    drawBar();
  };
  const run = (forever: boolean) => cleanItems(items.filter(isOn), forever, (on) => bar.classList.toggle("busy", on));
  const refresh = async () => {
    [items, big] = await Promise.all([call<Item[]>("junk"), call<Item[]>("big_files")]);
    draw();
  };
  body.append(h("p", { class: "muted empty" }, t("ui.loading")));
  void refresh();
  return { refresh };
}

const PARTS: Record<string, string> = { history: "--c1", worktrees: "--c2", program: "--c3", vm: "--c4", cache: "--c8", other: "--other" };
/** ИИ-агенты: сколько занимает каждый, из чего это состоит и какие проекты разрослись. */
function agentsPage(): Page {
  const body = h("div", { class: "scroll" });
  main.append(header(t("nav.agents")), body);
  const more = new Set<string>();
  const refresh = async () => {
    const list = await call<Agent[]>("agents");
    const y = body.scrollTop;
    body.replaceChildren(h("p", { class: "muted" }, t("agents.note")), list.length ? h("ul", { class: "folders" }, list.map((a) => {
      const d = a.day_ago === null ? 0 : a.size - a.day_ago;
      const parts = a.parts.filter((p) => p.size / a.size > 0.004);
      const shown = more.has(a.id) ? a.projects : a.projects.slice(0, 5);
      return h("li", { class: "agent" },
        h("div", { class: "row" }, h("div", { class: "grow1" }, h("b", { class: "mid" }, a.name), h("p", null, path(a.path))), spark(a.points),
          h("div", { class: "n" }, h("b", { class: "mid" }, size(a.size)), h("p", { class: "muted" }, t("folders.day", { delta: delta(d) }))),
          h("button", { class: "link", onclick: () => toMap(a.path) }, t("nav.map"))),
        h("div", { class: "bar", "aria-hidden": "true" }, parts.map((p) => h("i", { style: { "flex-grow": p.size / a.size, background: `var(${PARTS[p.kind]})` }, title: `${t("agents." + p.kind)}: ${size(p.size)}` }))),
        h("ul", { class: "legend" }, parts.map((p) => h("li", null, h("i", { style: { background: `var(${PARTS[p.kind]})` } }), h("span", null, t("agents." + p.kind)), h("b", null, size(p.size))))),
        a.projects.length > 0 && [h("h3", null, t("agents.projects")), h("ul", { class: "rows" }, shown.map((p) => h("li", { class: "find" },
          h("div", null, h("b", null, h("bdi", null, p.name)), " ", p.project ? path(p.project) : h("span", { class: "muted" }, t("agents.gone"))),
          h("b", { class: "n" }, size(p.size)),
          h("div", { class: "row end" }, h("span", { class: "muted" }, ago(p.mtime)), h("button", { class: "link", onclick: () => attempt(() => call("reveal", { path: p.path })) }, t("ui.reveal")))))),
          a.projects.length > 5 && h("button", { class: "link", onclick: () => { more.has(a.id) ? more.delete(a.id) : more.add(a.id); void refresh(); } }, more.has(a.id) ? t("ui.less") : t("ui.more", { n: num(a.projects.length - 5) }))],
        a.worktrees.length > 0 && h("p", { class: "muted" }, t("agents.trees", { n: num(a.worktrees.length) }), " ", h("button", { class: "link", onclick: () => show("clean") }, t("home.review"))));
    })) : h("p", { class: "muted empty" }, t("agents.empty")));
    body.scrollTop = y;
  };
  void refresh();
  return { refresh };
}

/** Приложения с их данными и удаление вместе с остатками. */
function appsPage(): Page {
  const body = h("div", { class: "scroll" });
  const find = h("input", { type: "search", placeholder: t("apps.search"), "aria-label": t("apps.search"), oninput: () => draw() });
  main.append(header(t("nav.apps"), find), body);
  let list: App[] = [];
  const remove = async (a: App) => {
    const pieces = await attempt(() => call<Piece[]>("app_pieces", { path: a.path }));
    if (!pieces) return;
    const on = new Set(pieces.filter((p) => !p.data).map((p) => p.path));
    const total = h("p");
    const count = () => total.replaceChildren(t("clean.trash_note", { size: size(a.size + pieces.filter((p) => on.has(p.path)).reduce((x, p) => x + p.size, 0)) }));
    const row = (p: Piece) => h("li", null, h("label", null, h("input", { type: "checkbox", checked: on.has(p.path), onchange: (e: Event) => { (e.target as HTMLInputElement).checked ? on.add(p.path) : on.delete(p.path); count(); } }), path(p.path)), h("b", { class: "n" }, size(p.size)));
    const rest = pieces.filter((p) => !p.data), data = pieces.filter((p) => p.data);
    count();
    const ok = await confirm(t("apps.title", { name: a.name }), [total,
      h("ul", { class: "going" }, h("li", null, path(a.path), h("b", { class: "n" }, size(a.size)))),
      rest.length > 0 && [h("p", null, h("b", null, t("apps.rest"))), h("ul", { class: "going" }, rest.map(row))],
      data.length > 0 && [h("p", null, h("b", null, t("apps.data")), " ", h("span", { class: "muted" }, t("apps.data_hint"))), h("ul", { class: "going" }, data.map(row))],
    ], t("ui.trash"));
    if (!ok) return;
    const out = await attempt(() => call<Outcome[]>("uninstall", { path: a.path, also: [...on] }));
    if (!out) return;
    const bad = out.filter((o) => o.error);
    toast(t("clean.done_trash", { size: size(out.filter((o) => !o.error).reduce((x, o) => x + o.size, 0)) }));
    if (bad.length) await confirm(t("clean.failed", { n: num(bad.length) }), h("ul", { class: "risky" }, bad.map((o) => h("li", null, path(o.path), ": ", say(o.error)))), "OK");
    void refresh();
  };
  const draw = () => {
    const q = find.value.trim().toLowerCase(), y = body.scrollTop;
    const v = list.filter((a) => a.name.toLowerCase().includes(q) || a.id.toLowerCase().includes(q));
    body.replaceChildren(v.length ? h("ul", { class: "rows" }, v.map((a) => h("li", { class: "find" },
      h("div", null, h("b", null, h("bdi", null, a.name)), " ", path(a.path)),
      h("div", { class: "n" }, h("b", null, size(a.size + a.data)), a.data > 1e6 && h("p", { class: "muted small" }, t("apps.with", { size: size(a.data) }))),
      h("div", { class: "row end" }, h("button", { onclick: () => attempt(() => call("reveal", { path: a.path })) }, t("ui.reveal")),
        a.running ? h("span", { class: "tag" }, t("busy.close", { name: a.name })) : h("button", { onclick: () => remove(a) }, t("apps.remove")))))) : h("p", { class: "muted empty" }, t("apps.empty")));
    body.scrollTop = y;
  };
  const refresh = async () => { list = await call<App[]>("apps"); draw(); };
  void refresh();
  return { refresh };
}

function reposPage(): Page {
  const body = h("div", { class: "scroll" });
  main.append(header(t("nav.repos")), body);
  const COL = [["src", "--c1"], ["git", "--c2"], ["deps", "--c3"], ["build", "--c4"]];
  const refresh = async () => {
    const list = (await call<Repo[]>("repos")).filter((r) => r.size > 1e6);
    const top = list[0]?.size || 1;
    const y = body.scrollTop;
    body.replaceChildren(list.length ? h("ul", { class: "legend" }, COL.map(([k, c]) => h("li", null, h("i", { style: { background: `var(${c})` } }), h("span", null, t(k === "src" ? "repo.src" : "kind." + k))))) : h("p", { class: "muted empty" }, t("repo.empty")),
      h("ul", { class: "repos" }, list.slice(0, 300).map((r) => {
        const parts = [Math.max(0, r.size - r.git - r.deps - r.build), r.git, r.deps, r.build];
        return h("li", null, h("button", { onclick: () => toMap(r.path) },
          h("span", null, h("b", null, h("bdi", null, r.name)), r.worktree && h("span", { class: "tag" }, "worktree"), " ", path(r.path)),
          h("span", { class: "muted" }, r.stack.join(", ")), h("span", { class: "muted n" }, ago(r.mtime)), h("b", { class: "n" }, size(r.size)),
          h("span", { class: "bar", style: { width: Math.max(2, (r.size / top) * 100) + "%" } }, parts.map((p, i) => p / r.size > 0.005 && h("i", { style: { "flex-grow": p / r.size, background: `var(${COL[i][1]})` }, title: `${t(i ? "kind." + COL[i][0] : "repo.src")}: ${size(p)}` })))));
      })));
    body.scrollTop = y;
  };
  void refresh();
  return { refresh };
}

/** Условия резкого роста одной строкой и пример под ними. */
function ruleEditor(rule: Rule, save: (r: Rule) => unknown) {
  const r = { ...rule };
  const box = h("div", { class: "rule" }), example = h("p", { class: "muted" });
  const explain = () => {
    const before = 10e9, a = r.gb * 1e9, b = (before * r.percent) / 100;
    const now = before + Math.max(3e8, r.both ? Math.max(a, b) : Math.min(a, b));
    const when = r.hours === 1 ? t("period.hours", { n: 1 }) : r.hours === 24 ? t("period.day") : t("period.days", { n: num(r.hours / 24) });
    example.replaceChildren(t("rule.example", { before: size(before), now: size(now) }), " ", when, ". ", t("rule.small", { size: size(3e8) }));
  };
  const set = (x: Partial<Rule>) => { Object.assign(r, x); explain(); void save({ ...r }); };
  const field = (key: "gb" | "percent", min: number, max: number, step: number) => h("input", { type: "number", min, max, step, value: r[key], "aria-label": t("rule.grew"), onchange: (e: Event) => {
    const i = e.target as HTMLInputElement;
    const v = Math.min(max, Math.max(min, Number(i.value) || min));
    i.value = String(v);
    set({ [key]: v });
  } });
  box.append(
    h("div", { class: "row wrap" }, h("span", null, t("rule.grew")), field("gb", 0.3, 10000, 0.1), t("unit.gb"),
      seg([1, 0], r.both ? 1 : 0, (v) => t(v ? "rule.and" : "rule.or"), (v) => set({ both: v === 1 })), field("percent", 0, 10000, 5), "%",
      seg([1, 24, 168], r.hours, (v) => t(v === 1 ? "period.h1" : v === 24 ? "period.d1" : "period.d7"), (v) => set({ hours: v }))),
    example);
  explain();
  return box;
}

function foldersPage(): Page {
  const body = h("div", { class: "scroll" });
  const add = async () => {
    const p = await open({ directory: true, multiple: false, defaultPath: st.home });
    if (typeof p === "string") { await attempt(() => call("add_folder", { path: p })); await refresh(); }
  };
  main.append(header(t("nav.folders"), h("button", { class: "primary", onclick: add }, t("folders.add"))), body);
  let openAt = "", ruleAt = "";
  const rules = (f: Folder, general: Rule) => {
    const put = (rule: FolderRule | null) => attempt(() => call("set_folder_rule", { path: f.path, rule }));
    const mode = f.rule?.mode ?? "general";
    const pick = h("select", { "aria-label": t("rule.button"), onchange: async () => { await put(pick.value === "general" ? null : pick.value === "off" ? { mode: "off" } : { mode: "own", ...general }); void refresh(); } },
      ["general", "own", "off"].map((m) => h("option", { value: m }, t("rule." + m))));
    pick.value = mode;
    return h("div", { class: "frule" }, pick, f.rule?.mode === "own" && ruleEditor({ gb: f.rule.gb, percent: f.rule.percent, both: f.rule.both, hours: f.rule.hours }, (r) => put({ mode: "own", ...r })));
  };
  const refresh = async () => {
    // Не перерисовываем поля, пока в них печатают.
    if (body.contains(document.activeElement) && document.activeElement instanceof HTMLInputElement) return;
    const [list, set] = await Promise.all([call<Folder[]>("folders", { days: 30 }), call<Settings>("settings")]);
    body.replaceChildren(list.length ? h("ul", { class: "folders" }, list.map((f) => {
      const d = f.size !== null && f.day_ago !== null ? f.size - f.day_ago : 0;
      return h("li", null,
        h("div", { class: "row" }, h("div", { class: "grow1" }, h("b", null, h("bdi", null, base_name(f.path))), h("p", null, path(f.path))),
          spark(f.points), h("div", { class: "n" }, h("b", { class: "mid" }, f.size === null ? t("err.gone") : size(f.size)), h("p", { class: "muted" }, t("folders.day", { delta: delta(d) }))),
          h("button", { class: "link", onclick: () => { openAt = openAt === f.path ? "" : f.path; void refresh(); } }, t("folders.chart")),
          h("button", { class: "link", onclick: () => { ruleAt = ruleAt === f.path ? "" : f.path; void refresh(); } }, t("rule.button")),
          h("button", { class: "link", onclick: () => toMap(f.path) }, t("nav.map")),
          h("button", { class: "link", onclick: async () => { await attempt(() => call("remove_folder", { path: f.path })); void refresh(); } }, t("folders.remove"))),
        ruleAt === f.path && rules(f, set.rule),
        openAt === f.path && lineChart(f.points, base_name(f.path)));
    })) : h("div", { class: "empty" }, h("p", null, t("folders.empty")), h("p", { class: "muted" }, t("folders.empty_hint"))));
  };
  void refresh();
  return { refresh };
}

function settingsPage(): Page {
  const body = h("div", { class: "scroll form" });
  main.append(header(t("nav.settings")), body);
  const refresh = async () => {
    const v = await call<Settings>("settings");
    const save = async (key: string, value: string) => {
      const r = await attempt(() => call<Settings>("set_setting", { key, value }));
      if (r && key === "lang") { await loadLang(r.lang_now); show("settings"); footer(); } else void refresh();
    };
    const check = (key: string, on: boolean, hint?: string) => h("label", { class: "opt" }, h("input", { type: "checkbox", checked: on, onchange: (e: Event) => save(key, (e.target as HTMLInputElement).checked ? "1" : "0") }), h("span", null, t("set." + key), hint && h("p", { class: "muted" }, hint)));
    const lang = h("select", { onchange: (e: Event) => save("lang", (e.target as HTMLSelectElement).value) }, h("option", { value: "auto" }, t("set.lang_auto")), Object.entries(LANGS).map(([c, n]) => h("option", { value: c }, n)));
    lang.value = v.lang;
    const rows: (Node | false)[] = [
      h("label", { class: "opt" }, h("span", null, t("set.lang")), lang),
      check("login", v.login), check("tray_title", v.tray_title), check("update", v.update), check("notify", v.notify),
      v.notify && h("div", { class: "opt under" }, ruleEditor(v.rule, (rule) => attempt(() => call("set_rule", { rule })))),
      v.notify && h("div", { class: "opt under col" }, h("div", { class: "row" }, h("span", { class: "grow1" }, t("rule.quiet"), h("p", { class: "muted" }, t("rule.quiet_hint"))), h("button", { onclick: async () => {
        const p = await open({ directory: true, multiple: false, defaultPath: st.home });
        if (typeof p === "string") { await attempt(() => call("set_quiet", { path: p, days: 0 })); void refresh(); }
      } }, t("rule.quiet_add"))),
        v.quiet.length > 0 && h("ul", { class: "quiet" }, v.quiet.map((q) => h("li", { class: "row" }, h("span", { class: "grow1" }, path(q.path)), h("span", { class: "muted" }, q.until ? t("rule.until", { date: date(q.until) }) : t("rule.forever")),
          h("button", { class: "link", onclick: async () => { await attempt(() => call("set_quiet", { path: q.path, days: null })); void refresh(); } }, t("rule.remove")))))),
      autoEditor(v.auto),
      googleEditor(),
      h("div", { class: "opt" }, h("span", null, t("access.title"), h("p", { class: "muted" }, t(st.full_access ? "access.on" : "access.text"))), !st.full_access && h("button", { onclick: () => call("open_access_settings") }, t("access.open"))),
      h("div", { class: "opt" }, h("span", null, t("set.rescan"), h("p", { class: "muted" }, t("set.rescan_hint"))), h("button", { disabled: st.scanning, onclick: () => call("rescan") }, t("set.rescan_do"))),
      updateRow(),
    ];
    body.replaceChildren(...rows.filter((r): r is Node => !!r));
  };
  void refresh();
  return { refresh: () => {} };
}

/** Google Диск через API: файл ключа, вход в браузере, отключение. */
function googleEditor() {
  const text = h("p", { class: "muted" }), keys = h("div", { class: "row" });
  const draw = async (busy = false) => {
    if (busy) {
      text.textContent = t("google.in_browser");
      return keys.replaceChildren(h("button", { onclick: () => call("google_cancel") }, t("ui.cancel")));
    }
    const g = await attempt(() => call<{ key: boolean; account: string | null }>("google_link"));
    if (!g) return;
    text.textContent = g.account !== null ? t("google.on", { account: g.account }) : t(g.key ? "google.ready" : "google.hint");
    const pick = h("button", { class: g.key ? "link" : "", onclick: async () => {
      const p = await open({ multiple: false, filters: [{ name: "JSON", extensions: ["json"] }] });
      if (typeof p === "string") { await attempt(() => call("google_key", { path: p })); void draw(); }
    } }, t("google.pick"));
    keys.replaceChildren(...(g.account !== null
      ? [h("button", { onclick: async () => { await attempt(() => call("google_forget")); void draw(); } }, t("google.off"))]
      : g.key ? [pick, h("button", { class: "primary", onclick: async () => { void draw(true); await attempt(() => call("google_connect")); void draw(); } }, t("google.connect"))] : [pick]));
  };
  void draw();
  return h("div", { class: "opt" }, h("span", null, t("google.title"), text), keys);
}

/** Автоочистка выключена, пока человек сам её не включит, и сразу видно, что она заберёт. */
function autoEditor(a: Auto) {
  const now = h("p", { class: "muted" });
  const save = async () => {
    await attempt(() => call("set_auto", { rule: a }));
    detail.hidden = !a.on;
    if (!a.on) return;
    const [n, bytes] = await call<[number, number]>("auto_preview", { rule: a });
    now.textContent = t("auto.now", { n: num(n), size: size(bytes) });
  };
  const pick = (values: number[], value: number, label: (n: number) => string, set: (n: number) => void) => {
    const e = h("select", { onchange: () => { set(+e.value); void save(); } }, [...new Set([...values, value])].sort((x, y) => x - y).map((n) => h("option", { value: n }, n ? label(n) : t("auto.any"))));
    e.value = String(value);
    return e;
  };
  const detail = h("div", { class: "rule", hidden: !a.on },
    h("label", { class: "row" }, h("span", { class: "grow1" }, t("auto.days")), pick([0, 14, 30, 60, 90], a.days, (n) => t("auto.n_days", { n: num(n) }), (n) => (a.days = n))),
    h("label", { class: "row" }, h("span", { class: "grow1" }, t("auto.free")), pick([0, 10, 20, 30, 50, 100], a.free_gb, (n) => size(n * 1e9), (n) => (a.free_gb = n))), now);
  const box = h("input", { type: "checkbox", checked: a.on, onchange: () => { a.on = box.checked; void save(); } });
  if (a.on) void save();
  return h("div", { class: "opt col" }, h("label", { class: "row" }, box, h("span", null, t("auto.title"), h("p", { class: "muted" }, t("auto.hint")))), detail);
}

function footer(files?: number) {
  bin.replaceChildren(icon("M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13"), h("span", null, t("junk.trash")), h("b", { class: "n" }, st.trash === null ? t("map.denied") : size(st.trash)));
  foot.replaceChildren(...(st.scanning || files !== undefined ? [t("scan.now", { n: num(files ?? 0) })] : [t("scan.files", { n: num(st.files) })]));
}
async function update() {
  st = await call<Status>("status");
  setHome(st.home);
  footer();
}

/** Корзина: что в ней лежит, и очистка после подтверждения. */
async function openTrash() {
  if (st.trash === null) {
    if (await confirm(t("junk.trash"), h("p", null, t("trash.no_access")), t("access.open"))) await call("open_access_settings");
    return;
  }
  const list = await attempt(() => call<{ name: string; ino: number; size: number }[]>("trash_list"));
  if (!list) return;
  if (!list.length) return toast(t("trash.empty"));
  const total = size(list.reduce((a, i) => a + i.size, 0));
  const ok = await confirm(t("trash.title", { size: total }), [
    h("p", null, t("trash.note")),
    h("p", null, h("button", { onclick: () => attempt(() => call("reveal", { path: st.home + "/.Trash/" + list[0].name })) }, t("ui.reveal"))),
    h("ul", { class: "going" }, list.slice(0, 100).map((i) => h("li", null, h("bdi", null, i.name), h("b", { class: "n" }, size(i.size))))),
    list.length > 100 && h("p", { class: "muted" }, t("trash.more", { n: num(list.length - 100) })),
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

/** Маленькое окно рядом с Системными настройками. */
async function helperWindow() {
  await loadLang((await call<Settings>("settings")).lang_now);
  document.body.classList.add("helper");
  const icon = h("img", { src: appIcon, alt: "Space Safer", draggable: true });
  // Браузерное перетаскивание отменяем: вместо него система начинает тащить само приложение.
  icon.addEventListener("dragstart", (e) => { e.preventDefault(); void call("drag_app"); });
  const plus = location.hash === "#helper-steps";
  // С macOS 27.3 список не принимает перетаскивание: программу кладут в окно выбора, которое открывает «+».
  const step = (key: string, now: boolean) => h("li", { class: now ? "" : "muted", "aria-current": now ? "step" : undefined }, t(key));
  const steps = (dialog: boolean) => h("ol", null, step("helper.open", !dialog), step("helper.plus", !dialog), step("helper.drop", dialog), step("helper.switch", false));
  const text = h("div", null, ...(plus ? [steps(false)] : [h("h2", null, t("helper.title")), h("p", { class: "muted" }, t("helper.text"))]));
  if (plus) await listen<boolean>("dialog", (e) => text.replaceChildren(steps(e.payload)));
  document.body.dataset.tauriDragRegion = "";
  app.replaceChildren(icon, text, h("button", { class: "x", "aria-label": t("ui.cancel"), onclick: () => call("close_helper") }, "✕"));
  await listen("granted", () => { icon.draggable = false; text.replaceChildren(h("h2", null, t("helper.done")), h("p", { class: "muted" }, t("access.on"))); });
}

async function start() {
  if (location.hash.startsWith("#helper")) return helperWindow();
  await loadLang((await call<Settings>("settings")).lang_now);
  await update();
  app.replaceChildren(h("div", { class: "rail" }, h("div", { class: "lights", "data-tauri-drag-region": true }), nav, bin, foot), main);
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
  await listen("changed", changed);
  await listen("alerts", changed);
  await listen<string>("page", (e) => show(e.payload));
  await listen<boolean>("scan", (e) => { st.scanning = e.payload; footer(); });
  await listen<[number, number]>("progress", (e) => {
    const [files, bytes] = e.payload;
    footer(files);
    const c = document.getElementById("count"), b = document.getElementById("bar");
    if (c) c.textContent = `${t("scan.now", { n: num(files) })} · ${size(bytes)}`;
    if (b) b.style.width = Math.min(98, (bytes / (st.disk.used || 1)) * 100) + "%";
  });
  await listen<[number, number, string]>("cleaning", (e) => {
    const p = document.querySelector(".action p");
    if (p) p.textContent = t("clean.progress", { i: num(e.payload[0]), n: num(e.payload[1]) });
  });
}
const log = (text: string) => void call("ui_log", { text }).catch(() => {});
window.addEventListener("error", (e) => log(`${e.message} ${e.filename}:${e.lineno}`));
window.addEventListener("unhandledrejection", (e) => log(say(e.reason)));
start().then(() => log(`готово: ${document.querySelectorAll("main *").length}`)).catch((e) => app.append(h("p", { class: "empty" }, say(e))));
