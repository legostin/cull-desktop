/** Страницы, которые открываются из «Очистки»: дубликаты и журнал. */
import { listen } from "@tauri-apps/api/event";
import { offload } from "./cloud";
import { ago, attempt, base_name, call, confirm, h, num, path, say, size, t, toast, type Msg } from "./lib";

type Group = { size: number; copies: { path: string; mtime: number }[] };
type Removed = { id: number; ts: number; how: string; path: string; size: number; back: string | null; restored: number | null };
type Outcome = { path: string; size: number; error: Msg | null };
type Page = { refresh: () => unknown; close?: () => void };

/** Идёт ли поиск: он продолжается, даже если открыть другой раздел. */
let running: Promise<unknown> | undefined;
/** Последний поиск дошёл до конца: пустой список тогда означает, что копий нет. */
let searched = false;
const picked = new Set<string>();

export function dupesPage(main: HTMLElement, top: HTMLElement): Page {
  const body = h("div", { class: "scroll" }), bar = h("footer", { class: "action" });
  main.append(top, body, bar);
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
    body.replaceChildren(h("p", { class: "muted" }, t("dupes.hint")));
    if (running) {
      body.append(h("div", { class: "finding" }, progress, note, h("button", { onclick: () => call("dupes_stop") }, t("ui.cancel"))));
      bar.hidden = true;
      return;
    }
    body.append(h("div", { class: "row head" }, h("button", { class: list.length ? "" : "primary", onclick: search }, t("dupes.find")),
      list.length > 0 && h("button", { class: "link", onclick: () => { spare.forEach((p) => picked.add(p)); draw(); } }, t("dupes.select"))));
    if (searched && !list.length) body.append(h("p", { class: "muted empty" }, t("dupes.empty")));
    list.forEach((g) => body.append(h("section", { class: "same" }, h("h3", null, h("bdi", null, base_name(g.copies[0].path)), " ", h("span", { class: "muted" }, `${size(g.size)} × ${num(g.copies.length)}`)),
      h("ul", { class: "going" }, g.copies.map((c, i) => {
        const last = g.copies.filter((x) => !picked.has(x.path)).length === 1 && !picked.has(c.path);
        // Последнюю оставшуюся копию отметить нельзя.
        return h("li", null, h("label", null, h("input", { type: "checkbox", checked: picked.has(c.path), disabled: last, onchange: () => { picked.has(c.path) ? picked.delete(c.path) : picked.add(c.path); draw(); } }), path(c.path), i === 0 && h("span", { class: "tag" }, t("dupes.oldest"))),
          h("span", { class: "row" }, h("span", { class: "muted" }, ago(c.mtime)), h("button", { class: "link", onclick: () => offload(c.path, g.size) }, t("cloud.send")), h("button", { class: "link", onclick: () => attempt(() => call("reveal", { path: c.path })) }, t("ui.reveal"))));
      })))));
    body.scrollTop = y;
    bar.hidden = !list.length;
    bar.replaceChildren(h("p", null, h("b", null, size(bytes())), " ", h("span", { class: "muted" }, t("clean.selected", { n: num(picked.size) }))),
      h("button", { class: "primary", disabled: !picked.size, onclick: remove }, t("ui.trash")));
  };
  const remove = async () => {
    const paths = [...picked];
    if (!(await confirm(t("clean.trash_title", { size: size(bytes()) }), [h("p", null, t("clean.trash_note", { size: size(bytes()) })), h("ul", { class: "going" }, paths.map((p) => h("li", null, path(p))))], t("ui.trash")))) return;
    const out = await attempt(() => call<Outcome[]>("dupes_trash", { paths }));
    if (!out) return;
    const bad = out.filter((o) => o.error);
    toast(t("clean.done_trash", { size: size(out.filter((o) => !o.error).reduce((a, o) => a + o.size, 0)) }));
    if (bad.length) await confirm(t("clean.failed", { n: num(bad.length) }), h("ul", { class: "risky" }, bad.map((o) => h("li", null, path(o.path), ": ", say(o.error)))), "OK");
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

export function journalPage(main: HTMLElement, top: HTMLElement): Page {
  const body = h("div", { class: "scroll" });
  main.append(top, body);
  const refresh = async () => {
    const list = await call<Removed[]>("journal");
    const y = body.scrollTop;
    body.replaceChildren(list.length ? h("ul", { class: "rows" }, list.map((r) => h("li", { class: "find" },
      h("div", null, h("b", null, h("bdi", null, base_name(r.path))), " ", path(r.path)),
      h("div", { class: "n" }, h("b", null, size(r.size)), h("p", { class: "muted small" }, t("journal.how." + r.how))),
      h("div", { class: "row end" }, h("span", { class: "muted" }, ago(r.ts)),
        r.restored ? h("span", { class: "tag" }, t("journal.restored")) : !r.back ? h("span", { class: "tag" }, t("journal.forever"))
          : h("button", { onclick: async () => { if (await attempt(async () => { await call("restore", { id: r.id }); return true; })) toast(t("journal.done")); void refresh(); } }, t("journal.restore"))))))
      : h("p", { class: "muted empty" }, t("journal.empty")));
    body.scrollTop = y;
  };
  void refresh();
  return { refresh };
}
