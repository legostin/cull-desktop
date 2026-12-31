/** Очистка, агенты, приложения, репозитории и отслеживаемые папки. */
import { open } from "@tauri-apps/plugin-dialog";
import { lineChart, spark, type Point } from "./charts";
import { ageSelect } from "./age";
import { chosen, cleanItems, FACE, isDirect, isFile, isTicked, ORDER, report, resetTicks, sum, type Item } from "./cleaning";
import { offload } from "./cloud";
import { copyTag } from "./copies";
import { act, badge, blank, by, entry, figure, guard, listing, look, picture, reveal, seg, sorter, waiting } from "./kit";
import { ago, attempt, base_name, call, confirm, delta, h, num, path, say, size, t } from "./lib";
import { header, main, now, show, toMap, type Age, type Folder, type FolderRule, type Outcome, type Page, type Rule, type Settings } from "./shell";

type Agent = { id: string; name: string; path: string; size: number; parts: { kind: string; size: number }[]; worktrees: [string, number][]; projects: { path: string; project: string | null; name: string; size: number; mtime: number }[]; day_ago: number | null; points: Point[] };
type App = { path: string; name: string; id: string; size: number; data: number; running: boolean };
type Piece = { path: string; size: number; data: boolean };
type Repo = { path: string; name: string; size: number; git: number; deps: number; build: number; mtime: number; worktree: boolean; stack: string[] };

/** Что раскрыто: виды находок, их мелкие строки и пояснения к отдельным находкам. */
const opened = new Set<string>();
const LEVELS = ["all", "safe", "review"] as const;
let level: (typeof LEVELS)[number] = "all";
/** Столько крупных строк видно сразу, остальные собраны в одну. */
const HEAD = 8;

/**
 * Все находки. Виды свёрнуты в строки с размером и общей галочкой, внутри сначала крупное,
 * а мелочь собрана в одну строку, чтобы длинный список можно было охватить взглядом.
 */
export function cleanPage(at = ""): Page {
  // Сюда ведёт предупреждение о нехватке места: прежние отметки снимаем, остаётся только безопасное.
  const low = at === "low";
  if (low) {
    resetTicks(false);
    level = "safe";
    at = "";
  }
  if (at) opened.add(at);
  const body = h("div", { class: "scroll" }, waiting(t("ui.loading"))), bar = h("footer", { class: "action" });
  const order = sorter<Item>("clean", { size: by.size, date: by.date, name: by.name((i) => i.title) }, () => draw());
  const find = h("input", { type: "search", placeholder: t("clean.search"), "aria-label": t("clean.search"), oninput: () => draw() });
  const age = h("span");
  const pickAll = h("button", { class: "link", title: t("clean.pick_hint"), onclick: () => { pickable().forEach((i) => chosen.set(i.path, true)); draw(); } }, t("clean.pick_all"));
  const pickNone = h("button", { class: "link", onclick: () => { resetTicks(true); draw(); } }, t("clean.pick_none"));
  const told = h("span", { class: "muted", "aria-live": "polite" });
  const picks = h("div", { class: "picks" }, pickAll, pickNone, told);
  main.append(header(t("nav.clean"), t("hint.clean"), [h("button", { onclick: () => show("dupes") }, t("dupes.title")), h("button", { onclick: () => show("journal") }, t("journal.title"))]),
    h("div", { class: "under-top" }, seg(LEVELS, level, (l) => t(l === "all" ? "clean.all" : l === "safe" ? "map.safe" : "map.review"), (l) => { level = l; only = undefined; draw(); }), h("div", { class: "row" }, find, age, order.el), picks), body, bar);
  let items: Item[] = [];
  let big: Item[] = [];
  /** Docker и симуляторы: приходят позже остального. */
  let direct: Item[] = [], asleep = false, all = false;
  /** Выбранное на момент открытия стоит первым. Дальше не меняется, чтобы строки не прыгали под курсором. */
  let first: Set<string> | undefined;
  const ahead = (a: Item, b: Item) => +first!.has(b.path) - +first!.has(a.path);
  const isFree = (i: Item) => i.level !== "blocked" && !i.busy;
  const isOn = (i: Item) => isFree(i) && isTicked(i);
  const tickAll = (v: Item[], label: string) => {
    const free = v.filter(isFree), on = free.filter(isOn).length;
    const box = h("input", { type: "checkbox", "aria-label": label, disabled: !free.length, checked: on > 0 && on === free.length, onclick: (e: Event) => e.stopPropagation(), onchange: (e: Event) => { free.forEach((i) => chosen.set(i.path, (e.target as HTMLInputElement).checked)); draw(); } });
    box.indeterminate = on > 0 && on < free.length;
    return box;
  };
  const flip = (key: string) => { opened.has(key) ? opened.delete(key) : opened.add(key); draw(); };
  /** Проходит вкладку, поиск и давность, то есть видно в списке. */
  const fits = (i: Item) => {
    const q = find.value.trim().toLowerCase();
    return (all || !i.young) && (level === "all" || i.level === level) && (!q || i.title.toLowerCase().includes(q) || i.path.toLowerCase().includes(q));
  };
  /** Что уйдёт по кнопкам внизу. Скрытое фильтром сюда не попадает: удалять можно только то, что человек видит. */
  const marked = () => items.filter((i) => isOn(i) && fits(i));
  /** Только отмеченное. Состав застывает при нажатии, чтобы снятая строка не исчезала под курсором. */
  let only: Set<string> | undefined;
  /** Что отметит «Выбрать все»: видимое в списке. Корзину не трогаем, у неё своя кнопка, и вернуть из неё удалённое нельзя. */
  const pickable = () => [...items, ...direct].filter((i) => isFree(i) && i.kind !== "trash" && fits(i) && (!only || only.has(i.path)));
  /** Рядом с кнопками видно, сколько рискованного среди отмеченного и что кнопки внизу не тронут. */
  const drawPicks = () => {
    const can = pickable(), away = direct.filter((i) => isOn(i) && fits(i)), risky = marked().filter((i) => i.level === "review").length;
    pickAll.disabled = can.every(isOn);
    pickNone.disabled = ![...items, ...direct].some(isOn);
    told.replaceChildren([risky > 0 && t("clean.pick_review", { n: num(risky) }), away.length > 0 && t("clean.pick_direct", { n: num(away.length) })].filter(Boolean).join(". "));
  };
  const drawBar = () => {
    const on = marked(), hidden = items.filter(isOn).length - on.length;
    bar.replaceChildren(h("p", null, figure(sum(on)), h("span", { class: "muted" }, t("clean.selected", { n: num(on.length) })),
      (only || on.length > 0) && h("button", { class: "link", "aria-pressed": String(!!only), onclick: () => { only = only ? undefined : new Set(on.map((i) => i.path)); body.scrollTop = 0; draw(); } }, t(only ? "clean.show_all" : "clean.show_marked")),
      hidden > 0 && h("span", { class: "muted aside-note" }, t("clean.marked_hidden", { n: num(hidden) }))),
      h("button", { class: "danger ghost", disabled: !on.length, onclick: () => run(true) }, t("clean.forever")),
      h("button", { class: "primary", disabled: !on.length, onclick: () => run(false) }, t("ui.trash")));
  };
  /** Одной кнопкой: только законченные worktrees. */
  const tidyTrees = (v: Item[]) => {
    const over = v.filter((i) => i.done && !i.busy && !i.young);
    return over.length > 0 && h("div", { class: "notice" }, h("p", null, h("b", null, t("find.done_trees")), h("span", { class: "muted" }, t("clean.trees_hint"))),
      h("button", { class: "primary", onclick: async () => { if (await cleanItems(over, false)) void refresh(); } }, t("clean.trees", { n: num(over.length), size: size(sum(over)) })));
  };
  /** Docker и симуляторы Корзины не знают, поэтому у них своя кнопка, а не общая внизу. */
  const removeDirect = (v: Item[]) => {
    const on = v.filter(isOn);
    return h("div", { class: "notice" }, h("p", null, h("span", { class: "muted" }, t(v[0].kind === "model" ? "clean.direct_ollama" : "clean.direct"))),
      h("button", { class: "danger", disabled: !on.length, onclick: async () => {
        const gone = await cleanItems(on, true, (x) => bar.classList.toggle("busy", x));
        if (gone) { direct = direct.filter((i) => !gone.includes(i.path)); void refresh(); }
      } }, t("clean.direct_do", { size: size(sum(on)) })));
  };
  const row = (i: Item, top: number, tick: boolean) => {
    const more = opened.has(i.path);
    return entry({
      lead: tick && h("input", { type: "checkbox", "aria-label": i.title, disabled: !isFree(i), checked: isOn(i), onchange: (e: Event) => { chosen.set(i.path, (e.target as HTMLInputElement).checked); draw(); } }),
      pic: isDirect(i) ? badge(...FACE[i.kind]) : picture(i.path, !isFile(i)), name: i.title, open: () => flip(i.path), dim: !!i.busy,
      tag: i.busy ? h("span", { class: "tag told" }, t("busy.close", { name: i.busy })) : i.level === "blocked" ? h("span", { class: "tag held" }, t(i.why[0]?.code.startsWith("shield.") ? "shield.tag" : "level.blocked"))
        : i.level !== "safe" && [tick && h("span", { class: "tag " + i.level }, t("level." + i.level)), i.kind !== "trash" && !isDirect(i) && copyTag(i.path, i.mtime)],
      at: isDirect(i) ? undefined : i.path, note: isDirect(i) && !more && say(i.what), meta: i.mtime > 0 && ago(i.mtime), size: i.size, part: i.size / top,
      acts: [act("info", t("clean.why"), () => flip(i.path)), isFile(i) && look(i.path), !tick && act("cloud", t("cloud.send"), () => offload(i.path, i.size)), !isDirect(i) && reveal(i.path)],
      more: more && h("p", { class: "note" }, say(i.what), ". ", i.branch && h("code", null, i.branch), i.branch && " ", i.why.map(say).join(". ") + (i.why.length ? "." : "")),
    });
  };
  /** Крупные строки и одна общая для остальных. */
  const rows = (k: string, v: Item[], tick: boolean) => {
    const top = Math.max(1, ...v.map((i) => i.size)), key = "tail:" + k;
    const heavy = new Set([...v].sort((a, b) => ahead(a, b) || by.size(a, b)).slice(0, HEAD));
    const fold = v.length > HEAD + 2 && !find.value && !only;
    const shown = order.sort(fold && !opened.has(key) ? v.filter((i) => heavy.has(i)) : v).sort(ahead);
    const tail = fold ? v.filter((i) => !heavy.has(i)) : [];
    return listing([...shown.map((i) => row(i, top, tick)), tail.length > 0 && entry({
      lead: tick && tickAll(tail, t("clean.tail")), pic: badge("copies", "var(--muted)"), name: t(opened.has(key) ? "ui.less" : "clean.tail"), open: () => flip(key),
      meta: t("find.items", { n: num(tail.length) }), size: sum(tail), part: sum(tail) / top,
    })], t("junk." + k));
  };
  const draw = () => {
    const y = body.scrollTop, q = find.value.trim();
    const every = [...items, ...direct];
    const shown = (i: Item) => fits(i) && (!only || only.has(i.path));
    const groups = [...ORDER.map((k) => [k, every.filter((i) => i.kind === k && shown(i)), true] as const), ["big_file", big.filter(shown), false] as const]
      .filter((g) => g[1].length).sort((a, b) => +b[1].some((i) => first!.has(i.path)) - +a[1].some((i) => first!.has(i.path)) || sum(b[1]) - sum(a[1]));
    const warn = low && now.st.low && h("div", { class: "notice low" }, badge("disk", "var(--bad)"), h("p", null, h("b", null, t("clean.low", { free: size(now.st.disk.free), size: size(sum(items.filter(isOn))) })), h("span", { class: "muted" }, t("clean.low_hint"))));
    body.replaceChildren(...(warn ? [warn] : []), ...(groups.length ? groups.map(([k, v, tick]) => {
      const isOpen = !!q || !!only || opened.has(k), ticked = tick ? v.filter(isOn).length : 0;
      return h("section", { class: "sheet kindset", "data-kind": k },
        h("div", { class: "kindhead" }, tick ? tickAll(v, t("junk." + k)) : h("span", { class: "nobox" }), 
          h("button", { "aria-expanded": String(isOpen), onclick: () => flip(k) }, badge(...FACE[k]), h("span", { class: "what" }, h("b", null, t("junk." + k)), h("span", { class: "muted" }, t("junk." + k + "_hint"))),
            h("span", { class: "meta" }, t("find.items", { n: num(v.length) }), ticked > 0 && h("em", { class: "ticked" }, t("clean.ticked", { n: num(ticked) }))), h("b", { class: "bytes" }, size(sum(v))), h("i", { class: "chevron" }))),
        // Свёрнутый вид не рисуем: в нём бывают сотни строк.
        isOpen && k === "worktree" && tidyTrees(v), isOpen && v.some(isDirect) && removeDirect(v.filter(isDirect)), isOpen && rows(k, v, tick));
    }) : [blank("clean", t(q || level !== "all" ? "clean.none" : "clean.empty"))]));
    const fresh = [...every, ...big].filter((i) => i.young);
    if (fresh.length && !all) body.append(h("div", { class: "aside" }, h("span", { class: "muted" }, t("age.hidden", { n: num(fresh.length), size: size(sum(fresh)) })), h("button", { class: "link", onclick: () => { all = true; draw(); } }, t("age.show"))));
    if (asleep) body.append(h("p", { class: "aside muted" }, t("clean.docker_off")));
    body.scrollTop = y;
    drawBar();
    drawPicks();
  };
  const run = (forever: boolean) => cleanItems(marked(), forever, (on) => bar.classList.toggle("busy", on)).then(() => refresh());
  const refresh = () => guard(body, async () => {
    [items, big] = await Promise.all([call<Item[]>("junk"), call<Item[]>("big_files")]);
    first ??= new Set(items.filter(isOn).map((i) => i.path));
    draw();
    if (at) body.querySelector(`[data-kind="${at}"]`)?.scrollIntoView({ block: "start" });
    at = "";
    void call<{ items: Item[]; asleep: boolean }>("direct").then((d) => { [direct, asleep] = [d.items, d.asleep]; draw(); }).catch(() => {});
  });
  const drawAge = async () => {
    const rule = (await call<Settings>("settings")).age;
    age.replaceChildren(ageSelect(rule.all, t("age.title"), async (n) => { all = false; await attempt(() => call<void>("set_age", { age: { ...rule, all: n } satisfies Age })); void drawAge(); void refresh(); }));
  };
  void drawAge();
  void refresh();
  return { refresh };
}

const PARTS: Record<string, string> = { history: "--c1", worktrees: "--c2", program: "--c3", vm: "--c4", cache: "--c8", other: "--other" };
/** ИИ-агенты: сколько занимает каждый, из чего это состоит и какие проекты разрослись. */
export function agentsPage(): Page {
  const body = h("div", { class: "scroll" }, waiting());
  const order = sorter<Agent["projects"][number]>("agents", { size: by.size, date: by.date, name: by.name((p) => p.name) }, () => refresh());
  main.append(header(t("nav.agents"), t("agents.note"), [order.el]), body);
  const more = new Set<string>();
  const refresh = () => guard(body, async () => {
    const list = await call<Agent[]>("agents");
    const y = body.scrollTop;
    body.replaceChildren(...(list.length ? list.map((a) => {
      const parts = a.parts.filter((p) => p.size / a.size > 0.004);
      const top = Math.max(1, ...a.projects.map((p) => p.size));
      const shown = order.sort(a.projects).slice(0, more.has(a.id) ? undefined : 5);
      return h("section", { class: "sheet agent" },
        h("div", { class: "lined" }, h("div", { class: "grow1" }, h("h2", null, a.name), path(a.path)), spark(a.points),
          h("div", { class: "n" }, figure(a.size), h("p", { class: "muted small" }, t("folders.day", { delta: delta(a.day_ago === null ? 0 : a.size - a.day_ago) }))),
          h("div", { class: "acts" }, act("map", t("slice.map"), () => toMap(a.path)), reveal(a.path))),
        h("div", { class: "bar", "aria-hidden": "true" }, parts.map((p) => h("i", { style: { "flex-grow": p.size / a.size, background: `var(${PARTS[p.kind]})` }, title: `${t("agents." + p.kind)}: ${size(p.size)}` }))),
        h("ul", { class: "legend" }, parts.map((p) => h("li", null, h("i", { style: { background: `var(${PARTS[p.kind]})` } }), h("span", null, t("agents." + p.kind)), h("b", null, size(p.size))))),
        a.projects.length > 0 && [h("h3", null, t("agents.projects")), listing(shown.map((p) => entry({
          pic: picture(p.path), name: p.name, at: p.project ?? undefined, note: !p.project && t("agents.gone"), meta: ago(p.mtime), size: p.size, part: p.size / top, acts: [reveal(p.path)],
        }))),
          a.projects.length > 5 && h("button", { class: "link", onclick: () => { more.has(a.id) ? more.delete(a.id) : more.add(a.id); void refresh(); } }, more.has(a.id) ? t("ui.less") : t("ui.more", { n: num(a.projects.length - 5) }))],
        a.worktrees.length > 0 && h("p", { class: "muted trees" }, t("agents.trees", { n: num(a.worktrees.length) }), " ", h("button", { class: "link", onclick: () => show("clean/worktree") }, t("home.review"))));
    }) : [blank("agents", t("agents.empty"))]));
    body.scrollTop = y;
  });
  void refresh();
  return { refresh };
}

/** Приложения с их данными и удаление вместе с остатками. */
export function appsPage(): Page {
  const body = h("div", { class: "scroll" }, waiting());
  const find = h("input", { type: "search", placeholder: t("apps.search"), "aria-label": t("apps.search"), oninput: () => draw() });
  const order = sorter<App>("apps", { size: (a, b) => b.size + b.data - a.size - a.data, name: by.name((a) => a.name), data: (a, b) => b.data - a.data }, () => draw());
  main.append(header(t("nav.apps"), t("hint.apps"), [find, order.el]), body);
  let list: App[] = [];
  const remove = async (a: App) => {
    const pieces = await attempt(() => call<Piece[]>("app_pieces", { path: a.path }));
    if (!pieces) return;
    const on = new Set(pieces.filter((p) => !p.data).map((p) => p.path));
    const total = h("p", { class: "muted" });
    const count = () => total.replaceChildren(t("clean.trash_note", { size: size(a.size + pieces.filter((p) => on.has(p.path)).reduce((x, p) => x + p.size, 0)) }));
    const row = (p: Piece) => h("li", null, h("label", null, h("input", { type: "checkbox", checked: on.has(p.path), onchange: (e: Event) => { (e.target as HTMLInputElement).checked ? on.add(p.path) : on.delete(p.path); count(); } }), path(p.path)), h("b", null, size(p.size)));
    const rest = pieces.filter((p) => !p.data), data = pieces.filter((p) => p.data);
    count();
    const ok = await confirm(t("apps.title", { name: a.name }), [total,
      h("ul", { class: "going" }, h("li", null, path(a.path), h("b", null, size(a.size)))),
      rest.length > 0 && [h("h3", null, t("apps.rest")), h("ul", { class: "going" }, rest.map(row))],
      data.length > 0 && [h("p", null, h("b", null, t("apps.data")), " ", h("span", { class: "muted" }, t("apps.data_hint"))), h("ul", { class: "going" }, data.map(row))],
    ], t("ui.trash"));
    if (!ok) return;
    const out = await attempt(() => call<Outcome[]>("uninstall", { path: a.path, also: [...on] }));
    if (out) await report(out, "clean.done_trash");
    void refresh();
  };
  const draw = () => {
    const q = find.value.trim().toLowerCase(), y = body.scrollTop;
    const v = order.sort(list.filter((a) => a.name.toLowerCase().includes(q) || a.id.toLowerCase().includes(q)));
    const top = Math.max(1, ...list.map((a) => a.size + a.data));
    body.replaceChildren(v.length ? h("div", { class: "sheet" }, listing(v.map((a) => entry({
      pic: picture(a.path), name: a.name, at: a.path, tag: a.running && h("span", { class: "tag told" }, t("busy.close", { name: a.name })),
      meta: a.data > 1e6 && t("apps.with", { size: size(a.data) }), size: a.size + a.data, part: (a.size + a.data) / top,
      acts: [reveal(a.path), h("button", { disabled: a.running, onclick: () => remove(a) }, t("apps.remove"))],
    })))) : blank("apps", t("apps.empty")));
    body.scrollTop = y;
  };
  const refresh = () => guard(body, async () => { list = await call<App[]>("apps"); draw(); });
  void refresh();
  return { refresh };
}

export function reposPage(): Page {
  const body = h("div", { class: "scroll" }, waiting());
  const COL = [["src", "--c1"], ["git", "--c2"], ["deps", "--c3"], ["build", "--c4"]];
  const word = (k: string) => t(k === "src" ? "repo.src" : "kind." + k);
  const order = sorter<Repo>("repos", { size: by.size, date: by.date, name: by.name((r) => r.name) }, () => draw());
  main.append(header(t("nav.repos"), t("hint.repos"), [order.el]), body);
  let list: Repo[] = [];
  const draw = () => {
    const top = Math.max(1, ...list.map((r) => r.size)), y = body.scrollTop;
    body.replaceChildren(...(list.length ? [
      h("ul", { class: "legend inline" }, COL.map(([k, c]) => h("li", null, h("i", { style: { background: `var(${c})` } }), h("span", null, word(k))))),
      h("div", { class: "sheet" }, listing(order.sort(list).slice(0, 300).map((r) => {
        const parts = [Math.max(0, r.size - r.git - r.deps - r.build), r.git, r.deps, r.build];
        return entry({
          pic: picture(r.path), name: r.name, open: () => toMap(r.path), at: r.path, tag: [r.worktree && h("span", { class: "tag" }, "worktree"), copyTag(r.path, r.mtime)],
          meta: [r.stack.length > 0 && h("div", null, r.stack.join(", ")), ago(r.mtime)], size: r.size, acts: [act("map", t("slice.map"), () => toMap(r.path)), reveal(r.path)],
          more: h("div", { class: "bar", style: { width: Math.max(2, (r.size / top) * 100) + "%" } }, parts.map((p, i) => p / r.size > 0.005 && h("i", { style: { "flex-grow": p / r.size, background: `var(${COL[i][1]})` }, title: `${word(COL[i][0])}: ${size(p)}` }))),
        });
      })))] : [blank("repos", t("repo.empty"))]));
    body.scrollTop = y;
  };
  const refresh = () => guard(body, async () => { list = (await call<Repo[]>("repos")).filter((r) => r.size > 1e6); draw(); });
  void refresh();
  return { refresh };
}

/** Условия резкого роста одной строкой и пример под ними. */
export function ruleEditor(rule: Rule, save: (r: Rule) => unknown) {
  const r = { ...rule };
  const box = h("div", { class: "rule" }), example = h("p", { class: "muted small" });
  const explain = () => {
    const before = 10e9, a = r.gb * 1e9, b = (before * r.percent) / 100;
    const after = before + Math.max(3e8, r.both ? Math.max(a, b) : Math.min(a, b));
    const when = r.hours === 1 ? t("period.hours", { n: 1 }) : r.hours === 24 ? t("period.day") : t("period.days", { n: num(r.hours / 24) });
    example.replaceChildren(t("rule.example", { before: size(before), now: size(after) }), " ", when, ". ", t("rule.small", { size: size(3e8) }));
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

export function foldersPage(): Page {
  const body = h("div", { class: "scroll" }, waiting());
  const add = async () => {
    const p = await open({ directory: true, multiple: false, defaultPath: now.st.home });
    if (typeof p === "string") { await attempt(() => call("add_folder", { path: p })); await refresh(); }
  };
  const button = () => h("button", { class: "primary", onclick: add }, t("folders.add"));
  const grew = (f: Folder) => (f.size !== null && f.day_ago !== null ? f.size - f.day_ago : 0);
  const order = sorter<Folder>("folders", { size: (a, b) => (b.size ?? 0) - (a.size ?? 0), growth: (a, b) => grew(b) - grew(a), name: by.name((f) => base_name(f.path)) }, () => refresh());
  main.append(header(t("nav.folders"), t("folders.empty_hint"), [order.el, button()]), body);
  let openAt = "", ruleAt = "";
  const rules = (f: Folder, general: Rule) => {
    const put = (rule: FolderRule | null) => attempt(() => call("set_folder_rule", { path: f.path, rule }));
    const pick = h("select", { "aria-label": t("rule.button"), onchange: async () => { await put(pick.value === "general" ? null : pick.value === "off" ? { mode: "off" } : { mode: "own", ...general }); void refresh(); } },
      ["general", "own", "off"].map((m) => h("option", { value: m }, t("rule." + m))));
    pick.value = f.rule?.mode ?? "general";
    return h("div", { class: "frule extra" }, pick, f.rule?.mode === "own" && ruleEditor({ gb: f.rule.gb, percent: f.rule.percent, both: f.rule.both, hours: f.rule.hours }, (r) => put({ mode: "own", ...r })));
  };
  const refresh = async () => {
    // Не перерисовываем поля, пока в них печатают.
    if (body.contains(document.activeElement) && document.activeElement instanceof HTMLInputElement) return;
    await guard(body, async () => {
      const [list, set] = await Promise.all([call<Folder[]>("folders", { days: 30 }), call<Settings>("settings")]);
      const y = body.scrollTop;
      body.replaceChildren(...(list.length ? order.sort(list).map((f) => h("section", { class: "sheet watched" },
        h("div", { class: "lined" }, picture(f.path), h("div", { class: "grow1" }, h("h2", null, h("bdi", null, base_name(f.path))), path(f.path)),
          spark(f.points), h("div", { class: "n" }, f.size === null ? h("b", null, t("err.gone")) : figure(f.size), h("p", { class: "muted small" }, t("folders.day", { delta: delta(grew(f)) })))),
        h("div", { class: "row wrap tasks" },
          h("button", { "aria-expanded": String(openAt === f.path), onclick: () => { openAt = openAt === f.path ? "" : f.path; void refresh(); } }, t("folders.chart")),
          h("button", { "aria-expanded": String(ruleAt === f.path), onclick: () => { ruleAt = ruleAt === f.path ? "" : f.path; void refresh(); } }, t("rule.button")),
          h("button", { onclick: () => toMap(f.path) }, t("slice.map")),
          h("button", { class: "link", onclick: async () => { await attempt(() => call("remove_folder", { path: f.path })); void refresh(); } }, t("folders.remove"))),
        ruleAt === f.path && rules(f, set.rule),
        openAt === f.path && h("div", { class: "extra" }, lineChart(f.points, base_name(f.path))))) : [blank("folders", t("folders.empty"), t("folders.empty_hint"), button())]));
      body.scrollTop = y;
    });
  };
  void refresh();
  return { refresh };
}
