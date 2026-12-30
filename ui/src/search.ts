/** Поиск по имени на всём диске. Крупное находится сразу, мелкие файлы ищутся отдельно и по просьбе. */
import { listen } from "@tauri-apps/api/event";
import { report } from "./cleaning";
import { act, badge, blank, by, entry, guard, listing, look, picture, reveal, seg, sorter } from "./kit";
import { ago, attempt, base_name, call, confirm, h, home, num, path, size, t } from "./lib";
import { header, main, toMap, type Outcome, type Page } from "./shell";

type Hit = { path: string; size: number; mtime: number; dir: boolean };
type Found = { hits: Hit[]; total: number };

const KINDS = ["all", "dirs", "files"] as const;
let kind: (typeof KINDS)[number] = "all";
/** Запрос остаётся, если сходить на карту и вернуться. */
let text = "";

export function searchPage(): Page {
  const body = h("div", { class: "scroll" });
  const find = h("input", { type: "search", class: "wide", placeholder: t("search.type"), "aria-label": t("nav.search"), value: text, oninput: () => { text = find.value; clearTimeout(wait); wait = window.setTimeout(run, 120); } });
  const order = sorter<Hit>("search", { size: by.size, date: by.date, name: by.name((i) => base_name(i.path)) }, () => draw());
  main.append(header(t("nav.search"), t("hint.search")),
    h("div", { class: "under-top" }, find, h("div", { class: "row" }, seg(KINDS, kind, (k) => t(k === "all" ? "clean.all" : "search." + k), (k) => { kind = k; draw(); }), order.el)), body);
  let wait = 0, turn = 0;
  let found: Found = { hits: [], total: 0 };
  /** Мелкие файлы: ещё не искали, ищем или уже нашли. */
  let small: Hit[] = [], state: "no" | "going" | "done" = "no", job = 0;

  const run = () => guard(body, async () => {
    const mine = ++turn;
    [small, state] = [[], "no"];
    const r = text.trim() ? await call<Found>("search", { text }) : { hits: [], total: 0 };
    if (mine !== turn) return;
    found = r;
    body.scrollTop = 0;
    draw();
  });
  const runSmall = async () => {
    const mine = turn;
    [small, state] = [[], "going"];
    draw();
    const r = await attempt(() => call<Found>("search_small", { text }));
    if (mine !== turn) return;
    if (r) small = r.hits;
    state = r ? "done" : "no";
    draw();
  };
  const trash = async (i: Hit) => {
    if (!(await confirm(t("map.trash_title", { name: base_name(i.path) }), [h("p", null, path(i.path)), h("p", null, t("clean.trash_note", { size: size(i.size) }))], t("ui.trash")))) return;
    const go = async (sure = {}) => { const o = await attempt(() => call<Outcome>("trash_path", { path: i.path, sure })); return o && [o]; };
    const out = await go();
    const gone = out ? await report(out, "clean.done_trash", go) : [];
    const left = (v: Hit[]) => v.filter((x) => !gone.some((g) => x.path === g || x.path.startsWith(g + "/")));
    found = { ...found, hits: left(found.hits) };
    small = left(small);
    draw();
  };
  const draw = () => {
    const y = body.scrollTop;
    if (!text.trim()) return body.replaceChildren(blank("search", t("search.type")));
    const v = [...found.hits, ...small].filter((i) => kind === "all" || i.dir === (kind === "dirs"));
    const top = Math.max(1, ...v.map((i) => i.size));
    const row = (i: Hit) => entry({
      pic: picture(i.path, i.dir), name: base_name(i.path), at: i.path, open: () => toMap(i.dir ? i.path : i.path.slice(0, i.path.lastIndexOf("/")) || "/"),
      meta: ago(i.mtime), size: i.size, part: i.size / top,
      acts: [look(i.path), reveal(i.path), i.path.startsWith(home + "/") && act("trash", t("ui.trash"), () => trash(i))],
    });
    const more = kind !== "dirs" && h("div", { class: "notice apart" }, badge("doc", "var(--muted)"),
      h("p", null, h("b", null, t("search.small")), h("span", { class: "muted" }, state === "going" ? t("search.going", { n: num(small.length) }) : state === "done" ? (small.length ? t("find.items", { n: num(small.length) }) : t("search.small_none")) : t("search.small_hint"))),
      state === "going" ? h("button", { onclick: () => call("search_stop") }, t("ui.cancel")) : state === "no" && h("button", { onclick: runSmall }, t("search.small_do")));
    body.replaceChildren(...[more, found.total > found.hits.length && h("p", { class: "aside muted" }, t("search.first", { n: num(found.hits.length), total: num(found.total) })),
      v.length ? h("div", { class: "sheet" }, listing(order.sort(v).map(row))) : blank("search", t("search.none"))].filter(Boolean) as Node[]);
    body.scrollTop = y;
  };
  // Найденное показываем по мере поступления, но список перерисовываем не чаще двух раз в секунду.
  let later = 0;
  const off = listen<[number, Hit]>("found", ({ payload: [id, hit] }) => {
    if (state !== "going" || id < job) return;
    if (id > job) [job, small] = [id, []];
    small.push(hit);
    later ||= window.setTimeout(() => { later = 0; if (state === "going") draw(); }, 500);
  });
  void run();
  find.focus();
  // Пока человек читает список, сам он не меняется.
  return { refresh: () => {}, close: () => { turn++; clearTimeout(wait); void call("search_stop"); void off.then((f) => f()); } };
}
