/** Находки: их виды, подсчёт без двойного счёта и удаление с подтверждением. */
import { attempt, call, confirm, h, num, path, say, size, t, toast, type Msg } from "./lib";
import type { Glyph } from "./kit";
import type { Outcome } from "./shell";

export type Item = { path: string; title: string; kind: string; size: number; mtime: number; level: "safe" | "review" | "blocked"; what: Msg; why: Msg[]; branch: string | null; picked: boolean; done: boolean; busy: string | null };

/** Значок и цвет вида. Цвета те же, что у групп на полоске обзора. */
export const FACE: Record<string, [Glyph, string]> = {
  artifact: ["build", "var(--c1)"], app_cache: ["cache", "var(--c8)"], dev_cache: ["cache", "var(--c8)"], xcode: ["build", "var(--c1)"],
  worktree: ["repos", "var(--c1)"], logs: ["doc", "var(--c8)"], download: ["down", "var(--c6)"], backup: ["phone", "var(--c3)"],
  agent_history: ["agents", "var(--c4)"], trash: ["trash", "var(--system)"], big_file: ["clock", "var(--c2)"],
};
export const ORDER = Object.keys(FACE).filter((k) => k !== "big_file");

/** Что человек отметил или снял сам. */
export const chosen = new Map<string, boolean>();

/** Сумма без двойного счёта вложенных папок. */
export const sum = (v: Item[]) => {
  const set = new Set(v.map((i) => i.path));
  return v.filter((i) => { for (let p = i.path, c; (c = p.lastIndexOf("/")) > 0; ) { p = p.slice(0, c); if (set.has(p)) return false; } return true; })
    .reduce((a, i) => a + i.size, 0);
};

/** Итог удаления: сколько ушло и что не удалось. */
export async function report(out: Outcome[], done: string) {
  const good = out.filter((o) => !o.error), bad = out.filter((o) => o.error);
  if (good.length) toast(t(done, { size: size(good.reduce((a, o) => a + o.size, 0)) }));
  if (bad.length) await confirm(t("clean.failed", { n: num(bad.length) }), h("ul", { class: "risky" }, bad.slice(0, 20).map((o) => h("li", null, path(o.path), ": ", say(o.error)))), "OK");
  return good.map((o) => o.path);
}

/** Показывает, что именно уйдёт, спрашивает и удаляет. Возвращает удалённые пути. */
export async function cleanItems(on: Item[], forever: boolean, busy?: (on: boolean) => void): Promise<string[] | undefined> {
  const risky = on.filter((i) => i.level === "review");
  const rest = on.filter((i) => i.level !== "review").sort((a, b) => b.size - a.size);
  const ok = await confirm(t(forever ? "clean.forever_title" : "clean.trash_title", { size: size(sum(on)) }), [
    h("p", { class: "muted" }, t(forever ? "clean.forever_note" : "clean.trash_note", { size: size(sum(on)) })),
    risky.length > 0 && [h("p", null, h("b", null, t("clean.risky", { n: num(risky.length) }))), h("ul", { class: "risky" }, risky.map((i) => h("li", null, h("bdi", null, i.title), ": ", i.why.map(say).join(". "))))],
    rest.length > 0 && h("ul", { class: "going" }, rest.map((i) => h("li", null, h("span", null, h("bdi", null, i.title), " ", path(i.path)), h("b", null, size(i.size))))),
  ], t(forever ? "clean.forever" : "ui.trash"), forever);
  if (!ok) return;
  busy?.(true);
  const out = await attempt(() => call<Outcome[]>("clean", { paths: on.map((i) => i.path), forever }));
  busy?.(false);
  if (!out) return;
  const gone = await report(out, forever ? "clean.done_forever" : "clean.done_trash");
  gone.forEach((p) => chosen.delete(p));
  return gone;
}
