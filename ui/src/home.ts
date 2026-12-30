/** Обзор и «Что изменилось». */
import { kindsBar, lineChart, type Point, type Share } from "./charts";
import { cleanItems, FACE, ORDER, sum, type Item } from "./cleaning";
import { offload } from "./cloud";
import { badge, blank, by, entry, figure, group, guard, listing, picture, reveal, seg, sorter, waiting } from "./kit";
import { ago, attempt, base_name, call, date, h, num, size, t } from "./lib";
import { header, main, now, show, toMap, type Growth, type Page, type Settings } from "./shell";
import { slicePanel } from "./slice";
import { updateNotice } from "./update";

type Changes = { since: number; before: number | null; now: number; grown: Growth[]; shrunk: Growth[] };

const period = (d: number) => t(d === 1 ? "period.d1" : d === 7 ? "period.d7" : d === 30 ? "period.d30" : "period.d365");
const moment = (ts: number) => t("home.since", { date: date(ts, { day: "numeric", month: "short", hour: "numeric", minute: "2-digit" }) });

/** Выросшая или уменьшившаяся папка: было, стало, разница и причины. */
function changeRow(g: Growth, top: number, extra?: { note?: string; more?: Node }) {
  const d = g.now - g.before;
  const at = g.now ? g.path : g.path.slice(0, g.path.lastIndexOf("/")) || "/";
  return entry({
    pic: picture(g.path), name: base_name(g.path), at: g.path, open: () => toMap(at),
    note: (g.causes.length > 0 || extra?.note) && h("span", { class: "causes" }, extra?.note && h("span", null, extra.note),
      g.causes.map((c) => h("span", null, h("bdi", null, c.name), c.kind ? ` (${t("kind." + c.kind)})` : "", " ", h("b", null, "+" + size(c.size))))),
    size: (d > 0 ? "+" : "−") + size(Math.abs(d)), part: Math.abs(d) / top, under: h("p", null, `${size(g.before)} → ${size(g.now)}`), more: extra?.more,
  });
}

let span = 1;
/** Что изменилось с выбранного дня: рост с причинами и то, что освободилось. */
export function changesPage(): Page {
  const body = h("div", { class: "scroll" }, waiting());
  const order = sorter<Growth>("changes", {
    growth: (a, b) => Math.abs(b.now - b.before) - Math.abs(a.now - a.before), size: (a, b) => b.now - a.now, name: by.name((g) => base_name(g.path)),
  }, () => refresh());
  main.append(header(t("nav.changes"), t("hint.changes"), [order.el, seg([1, 7, 30], span, period, (d) => { span = d; void refresh(); })]), body);
  const load = async () => {
    const [c, pts] = await Promise.all([call<Changes>("changes", { days: span }), call<Point[]>("history", { key: "disk", days: span })]);
    const y = body.scrollTop;
    if (!c.since) return body.replaceChildren(blank("changes", t("nav.changes"), t("changes.early")));
    const rows = (v: Growth[]) => {
      const top = Math.max(1, ...v.map((g) => Math.abs(g.now - g.before)));
      return v.length ? listing(order.sort(v).map((g) => changeRow(g, top))) : h("p", { class: "muted calm" }, t("home.grown_empty"));
    };
    const d = c.before === null ? 0 : c.now - c.before;
    body.replaceChildren(
      h("div", { class: "sheet pad delta" }, h("div", null, c.before === null ? figure(c.now) : figure(Math.abs(d), d > 0 ? "+" : d < 0 ? "−" : ""),
        c.before !== null && h("p", null, t("changes.used", { before: size(c.before), now: size(c.now) })), h("p", { class: "muted" }, moment(c.since))), lineChart(pts, t("home.history"), 170)),
      group(t("home.grown"), false, [rows(c.grown)]), group(t("changes.shrunk"), false, [rows(c.shrunk)]));
    body.scrollTop = y;
  };
  const refresh = () => guard(body, load);
  void refresh();
  return { refresh };
}

/** Прогноз показываем вместе с темпом, а если замеров мало, так и говорим. */
function forecast() {
  const f = now.st.forecast;
  if (f.state === "early") return t("home.forecast_early", { n: num(f.days) });
  if (f.state === "steady") return t("home.forecast_steady");
  const text = `${t("home.days_left", { n: num(f.days) })} (${t("home.per_day", { size: size(f.per_day) })})`;
  return f.days <= 14 ? h("b", { class: "warn" }, text) : text;
}

let days = 7;
export function homePage(): Page {
  const hero = h("section"), detail = h("section"), chart = h("section"), grown = h("section"), finds = h("section", null, h("div", { class: "group" }, waiting()));
  main.append(header(t("nav.home"), false), hero, detail, finds, h("div", { class: "cols" }, chart, grown));
  let kinds: Share[] = [];
  let items: Item[] = [];
  let part = "";
  const clean = async (v: Item[]) => { if (v.length && await cleanItems(v, false)) void refresh(); };
  const drawPart = slicePanel<Item>(detail, {
    map: toMap,
    safe: (p) => items.filter((i) => i.level === "safe" && !i.busy && (i.kind !== "worktree" || i.done) && (i.path === p || i.path.startsWith(p + "/"))),
    sum, clean,
  }, () => pick(part));
  const showPart = () => attempt(() => drawPart(part, { outside: now.st.outside, free: now.st.disk.free, access: now.st.full_access }));
  /** Повторное нажатие на тот же цвет закрывает подробности. */
  const pick = (key: string) => { part = part === key ? "" : key; drawHero(); void showPart(); };
  main.onkeydown = (e) => { if (e.key === "Escape" && part && !document.querySelector("dialog[open]")) pick(part); };
  const notice = updateNotice();
  const drawHero = () => {
    const st = now.st, d = st.disk;
    const held = (document.activeElement as HTMLElement | null)?.dataset?.part;
    hero.replaceChildren(
      h("div", { class: "lead2" },
        h("div", { class: "sheet pad hero" },
          h("div", { class: "facts" }, figure(d.free), h("div", null, h("p", { class: "of" }, t("home.free_of", { total: size(d.total) })), h("p", { class: "muted" }, forecast()))),
          kindsBar(kinds, st.outside, d.free, false, { on: part, go: pick })),
        h("div", { class: "sheet pad reclaim" }, badge("clean", "var(--c1)"),
          h("div", null, figure(st.reclaim), h("p", { class: "muted" }, t("home.reclaim"))),
          h("div", { class: "row" }, h("button", { class: "primary", disabled: !st.reclaim, onclick: async () => clean((await call<Item[]>("junk")).filter((i) => i.picked && i.level === "safe" && !i.busy)) }, t("home.clean_now")),
            h("button", { onclick: () => show("clean") }, t("home.review"))))),
      now.st.low && h("div", { class: "notice low" }, badge("disk", "var(--bad)"), h("p", null, h("b", null, t("notify.low_title")), h("span", { class: "muted" }, t(st.reclaim ? "notify.low_body" : "notify.low_none", { free: size(d.free), junk: size(st.reclaim) }))),
        h("button", { class: "primary", onclick: () => show("clean/low") }, t("home.review"))) || "",
      notice);
    if (held) hero.querySelector<HTMLElement>(`[data-part="${held}"]`)?.focus();
  };
  /** Самое крупное из того, с чем можно что-то сделать прямо сейчас. */
  const drawFinds = async () => {
    let big: Item[];
    [items, big] = await Promise.all([call<Item[]>("junk"), call<Item[]>("big_files")]);
    [items, big] = [items.filter((i) => !i.young), big.filter((i) => !i.young)];
    const list: { size: number; row: (top: number) => Node }[] = [];
    for (const k of ORDER) {
      const v = items.filter((i) => i.kind === k && i.level === "safe" && !i.busy);
      // Worktrees и Корзину одним нажатием не чистим: сначала человек смотрит список.
      const over = k === "worktree" ? v.filter((i) => i.done) : [];
      const use = over.length ? over : v;
      if (!use.length) continue;
      const quick = over.length > 0 || !["worktree", "trash", "backup"].includes(k);
      const bytes = sum(use), look = () => show("clean/" + k);
      list.push({ size: bytes, row: (top) => entry({
        pic: badge(...FACE[k]), name: over.length ? t("find.done_trees") : t("junk." + k), open: look, note: over.length ? t("clean.trees_hint") : t("junk." + k + "_hint"),
        meta: t("find.items", { n: num(use.length) }), size: bytes, part: bytes / top,
        acts: [h("button", { onclick: quick ? () => clean(use) : look }, t(quick ? "home.clean_now" : "home.review"))],
      }) });
    }
    for (const i of big.slice(0, 2)) list.push({ size: i.size, row: (top) => entry({
      pic: picture(i.path, false), name: i.title, at: i.path, meta: ago(i.mtime), size: i.size, part: i.size / top,
      acts: [reveal(i.path), h("button", { onclick: () => offload(i.path, i.size) }, t("cloud.send"))],
    }) });
    list.sort(by.size as (a: { size: number }, b: { size: number }) => number);
    finds.replaceChildren(list.length ? group(t("home.findings"), t("home.findings_hint"), [listing(list.slice(0, 4).map((f) => f.row(list[0].size)))], h("button", { class: "link", onclick: () => show("clean") }, t("nav.clean"))) : "");
  };
  const drawChart = async () => {
    const pts = await call<Point[]>("history", { key: "disk", days });
    chart.replaceChildren(group(t("home.history"), false, [lineChart(pts, t("home.history"), 230)],
      seg([1, 7, 30, 365], days, period, (d) => { days = d; void drawChart(); void drawGrown(); })));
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
    const top = rows.length ? Math.max(1, rows[0].g.now - rows[0].g.before) : 1;
    grown.replaceChildren(group(t("home.grown"), since ? moment(since) : false, [
      rows.length ? listing(rows.slice(0, 8).map(({ g, alert }) => {
        const hush = (n: number) => async () => { await attempt(() => call("set_quiet", { path: alert![1], days: n })); void drawGrown(); };
        return changeRow(g, top, alert && { note: t("home.told", { ago: ago(alert[0]) }), more: quiet.has(alert[1]) ? h("p", { class: "muted small" }, t("rule.quiet"))
          : h("div", { class: "row wrap" }, h("button", { class: "link", onclick: hush(7) }, t("rule.pause")), h("button", { class: "link", onclick: hush(0) }, t("rule.exclude"))) });
      })) : h("p", { class: "muted calm" }, t("home.grown_empty"))],
      h("button", { class: "link", onclick: () => show("changes") }, t("nav.changes"))));
  };
  const refresh = async () => {
    kinds = (await call<{ kinds: Share[] }>("inside", { path: "/" }).catch(() => ({ kinds: [] }))).kinds;
    // Пока человек читает подсказку на полоске, её не перерисовываем.
    if (!hero.querySelector(".tip:not([hidden])")) drawHero();
    await Promise.all([guard(finds, drawFinds), guard(chart, drawChart), guard(grown, drawGrown)]);
    if (part) await showPart();
  };
  drawHero();
  void refresh();
  return { refresh, close: () => (main.onkeydown = null) };
}
