/** Страницы, которые открываются из «Очистки»: дубликаты и журнал. */
import { listen } from "@tauri-apps/api/event";
import { report } from "./cleaning";
import { bringBack, offload } from "./cloud";
import { act, blank, by, entry, figure, guard, listing, look, picture, reveal, sorter, waiting } from "./kit";
import { ago, attempt, base_name, call, confirm, h, num, path, say, size, t, toast, type Msg } from "./lib";
import type { Outcome, Page } from "./shell";

type Group = { size: number; copies: { path: string; mtime: number }[] };
type Removed = { id: number; ts: number; how: string; path: string; size: number; back: string | null; restored: number | null; away: { place: string } | null };
type Top = (tools: Node[]) => Node;

/** Идёт ли поиск: он продолжается, даже если открыть другой раздел. */
let running: Promise<unknown> | undefined;
/** Последний поиск дошёл до конца: пустой список тогда означает, что копий нет. */
let searched = false;
const picked = new Set<string>();

export function dupesPage(main: HTMLElement, top: Top): Page {
  const body = h("div", { class: "scroll" }), bar = h("footer", { class: "action" });
  const order = sorter<Group>("dupes", { spare: (a, b) => b.size * (b.copies.length - 1) - a.size * (a.copies.length - 1), size: by.size, name: by.name((g) => base_name(g.copies[0].path)) }, () => draw());
  main.append(top([order.el]), body, bar);
  let list: Group[] = [];
  const bytes = () => list.reduce((a, g) => a + g.size * g.copies.filter((c) => picked.has(c.path)).length, 0);
  const progress = h("progress", { "aria-label": t("dupes.title") });
  const note = h("p", { class: "muted" }, t("ui.loading"));
  const search = async () => {
    picked.clear();
    progress.removeAttribute("value");
    searched = false;
    running = call("dupes_find").then(() => (searched = true)).catch((e) => toast(say(e as Msg), true)).finally(() => (running = undefined));
    draw();
    await running;
    void refresh();
  };
  const draw = () => {
    const y = body.scrollTop;
    const spare = list.flatMap((g) => g.copies.slice(1).map((c) => c.path));
    if (running) {
      body.replaceChildren(h("div", { class: "sheet finding" }, note, progress, h("button", { onclick: () => call("dupes_stop") }, t("ui.cancel"))));
      bar.hidden = true;
      return;
    }
    bar.hidden = !list.length;
    if (!list.length) return body.replaceChildren(blank("copies", t(searched ? "dupes.empty" : "dupes.title"), searched ? false : t("dupes.hint"), h("button", { class: "primary", onclick: search }, t("dupes.find"))));
    body.replaceChildren(h("div", { class: "row" }, h("button", { onclick: search }, t("dupes.find")), h("button", { onclick: () => { spare.forEach((p) => picked.add(p)); draw(); } }, t("dupes.select"))),
      ...order.sort(list).map((g) => h("section", { class: "group" }, h("header", null, h("h2", null, h("bdi", null, base_name(g.copies[0].path))), h("span", { class: "muted" }, `${size(g.size)} × ${num(g.copies.length)}`)),
        h("div", { class: "sheet" }, listing(g.copies.map((c, i) => {
          // Последнюю оставшуюся копию отметить нельзя.
          const last = g.copies.filter((x) => !picked.has(x.path)).length === 1 && !picked.has(c.path);
          return entry({
            lead: h("input", { type: "checkbox", "aria-label": c.path, checked: picked.has(c.path), disabled: last, onchange: () => { picked.has(c.path) ? picked.delete(c.path) : picked.add(c.path); draw(); } }),
            pic: picture(c.path, false), name: base_name(c.path), tag: i === 0 && h("span", { class: "tag" }, t("dupes.oldest")), at: c.path, meta: ago(c.mtime), size: g.size,
            acts: [act("cloud", t("cloud.send"), () => offload(c.path, g.size)), look(c.path), reveal(c.path)],
          });
        }))))));
    body.scrollTop = y;
    bar.replaceChildren(h("p", null, figure(bytes()), h("span", { class: "muted" }, t("clean.selected", { n: num(picked.size) }))),
      h("button", { class: "primary", disabled: !picked.size, onclick: remove }, t("ui.trash")));
  };
  const remove = async () => {
    const paths = [...picked];
    if (!(await confirm(t("clean.trash_title", { size: size(bytes()) }), [h("p", null, t("clean.trash_note", { size: size(bytes()) })), h("ul", { class: "going" }, paths.map((p) => h("li", null, path(p))))], t("ui.trash")))) return;
    const out = await attempt(() => call<Outcome[]>("dupes_trash", { paths }));
    if (!out) return;
    await report(out, "clean.done_trash");
    picked.clear();
    void refresh();
  };
  const refresh = async () => {
    list = await call<Group[]>("dupes");
    const have = new Set(list.flatMap((g) => g.copies.map((c) => c.path)));
    picked.forEach((p) => have.has(p) || picked.delete(p));
    draw();
  };
  const off = listen<[number, number]>("dupes", ({ payload: [done, total] }) => {
    progress.max = total || 1;
    progress.value = done;
    note.textContent = t("dupes.progress", { done: size(done), total: size(total) });
  });
  void refresh();
  // Поиск мог начаться при прошлом открытии страницы.
  void running?.then(() => refresh());
  return { refresh: () => running || refresh(), close: () => void off.then((f) => f()) };
}

export function journalPage(main: HTMLElement, top: Top): Page {
  const body = h("div", { class: "scroll" }, waiting());
  const order = sorter<Removed>("journal", { date: (a, b) => b.ts - a.ts, size: by.size, name: by.name((r) => base_name(r.path)) }, () => refresh());
  main.append(top([order.el]), body);
  const refresh = () => guard(body, async () => {
    const list = await call<Removed[]>("journal");
    const y = body.scrollTop;
    body.replaceChildren(list.length ? h("div", { class: "sheet" }, listing(order.sort(list).map((r) => entry({
      pic: picture(r.path, !/\.\w{2,4}$/.test(r.path)), name: base_name(r.path), at: r.path, tag: h("span", { class: "tag" }, t("journal.how." + r.how)), meta: ago(r.ts), size: r.size,
      acts: [r.restored ? h("span", { class: "muted small" }, t("journal.restored")) : !r.back && !r.away ? h("span", { class: "muted small" }, t("journal.forever"))
        : h("button", { onclick: async () => {
          try {
            await call("restore", { id: r.id });
            toast(t("journal.done"));
          } catch (e) {
            // Корзину уже очистили, но архив лежит в облаке.
            if (r.away && ["journal.gone", "journal.no_access"].includes((e as Msg).code)) await bringBack(r.id);
            else toast(say(e as Msg), true);
          }
          void refresh();
        } }, t("journal.restore"))],
    })))) : blank("clock", t("journal.empty")));
    body.scrollTop = y;
  });
  void refresh();
  return { refresh };
}
