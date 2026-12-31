/** Находки: их виды, подсчёт без двойного счёта и удаление с подтверждением. */
import { unlockButton } from "./copies";
import { attempt, call, confirm, h, num, path, say, size, t, toast, type Msg } from "./lib";
import type { Glyph } from "./kit";
import type { Outcome } from "./shell";

export type Item = { path: string; title: string; kind: string; size: number; mtime: number; level: "safe" | "review" | "blocked"; what: Msg; why: Msg[]; branch: string | null; picked: boolean; done: boolean; young: boolean; busy: string | null };

/** Значок и цвет вида. Цвета те же, что у групп на полоске обзора. */
export const FACE: Record<string, [Glyph, string]> = {
  artifact: ["build", "var(--c1)"], app_cache: ["cache", "var(--c8)"], dev_cache: ["cache", "var(--c8)"], xcode: ["build", "var(--c1)"],
  worktree: ["repos", "var(--c1)"], logs: ["doc", "var(--c8)"], download: ["down", "var(--c6)"], backup: ["phone", "var(--c3)"],
  model: ["chip", "var(--c4)"], capture: ["photo", "var(--c2)"], dump: ["data", "var(--c7)"], vm: ["screen", "var(--c6)"],
  docker: ["ship", "var(--c7)"], simulator: ["phone", "var(--c1)"],
  agent_history: ["agents", "var(--c4)"], trash: ["trash", "var(--system)"], big_file: ["clock", "var(--c2)"],
};
export const ORDER = Object.keys(FACE).filter((k) => k !== "big_file");

/** Живёт внутри Docker, симуляторов или Ollama: удаляется сразу, минуя Корзину. */
export const isDirect = (i: Item) => !i.path.startsWith("/");

/** Отдельный файл: у него есть содержимое, которое можно посмотреть. */
export const isFile = (i: Item) => ["big_file", "download", "capture", "dump"].includes(i.kind) || i.what.code === "what.log_file";

/** Что человек отметил или снял сам. */
export const chosen = new Map<string, boolean>();
/** Человек снял все выделения: то, что найдётся позже, само уже не отмечается. */
let bare = false;
export const isTicked = (i: Item) => chosen.get(i.path) ?? (i.picked && !bare);
/** `empty`: снять всё. Иначе вернуть отметки, которые предлагает программа. */
export const resetTicks = (empty: boolean) => { chosen.clear(); bare = empty; };

/** Сумма без двойного счёта вложенных папок. */
export const sum = (v: Item[]) => {
  const set = new Set(v.map((i) => i.path));
  return v.filter((i) => { for (let p = i.path, c; (c = p.lastIndexOf("/")) > 0; ) { p = p.slice(0, c); if (set.has(p)) return false; } return true; })
    .reduce((a, i) => a + i.size, 0);
};

/** Причины, которые человек прочитал и принял: коды по путям. */
export type Sure = Record<string, string[]>;
/**
 * Итог удаления: сколько ушло и что осталось. Если программа остановилась из осторожности, а не потому что нельзя,
 * `again` отправит оставшееся в Корзину с согласия человека.
 */
export async function report(out: Outcome[], done: string, again?: (sure: Sure) => Promise<Outcome[] | undefined>, on?: (path: string) => string | undefined): Promise<string[]> {
  const good = out.filter((o) => !o.error), held = out.filter((o) => o.error && o.soft.length && again), bad = out.filter((o) => o.error && !held.includes(o));
  if (good.length) toast(t(done, { size: size(good.reduce((a, o) => a + o.size, 0)) }));
  if (bad.length) await confirm(t("clean.failed", { n: num(bad.length) }), h("ul", { class: "risky" }, bad.slice(0, 20).map((o) => h("li", null, o.path.startsWith("/") ? path(o.path) : on?.(o.path) ?? o.path, ": ", say(o.error), o.error!.code.startsWith("shield.") && [" ", unlockButton(o.path, o.error!, () => document.querySelector<HTMLDialogElement>("dialog[open]")?.close())]))), "OK");
  const gone = good.map((o) => o.path);
  if (held.length) {
    const shown = held.slice(0, 30);
    const ok = await confirm(t("clean.held", { n: num(held.length) }), [
      h("ul", { class: "risky" }, shown.map((o) => h("li", null, h("b", null, path(o.path)), o.soft.map((m) => h("div", null, say(m)))))),
      h("p", { class: "muted" }, t("clean.held_hint")),
    ], t("clean.anyway"));
    // Согласие относится только к тому, что было на экране.
    const more = ok && (await again!(Object.fromEntries(shown.map((o) => [o.path, o.soft.map((m) => m.code)]))));
    if (more) gone.push(...(await report(more, "clean.done_trash")));
  }
  return gone;
}

/** Показывает, что именно уйдёт, спрашивает и удаляет. Возвращает удалённые пути. */
export async function cleanItems(on: Item[], forever: boolean, busy?: (on: boolean) => void): Promise<string[] | undefined> {
  const risky = on.filter((i) => i.level === "review");
  const rest = on.filter((i) => i.level !== "review").sort((a, b) => b.size - a.size);
  const ok = await confirm(t(forever ? "clean.forever_title" : "clean.trash_title", { size: size(sum(on)) }), [
    h("p", { class: "muted" }, t(forever ? "clean.forever_note" : "clean.trash_note", { size: size(sum(on)) })),
    risky.length > 0 && [h("p", null, h("b", null, t("clean.risky", { n: num(risky.length) }))), h("ul", { class: "risky" }, risky.map((i) => h("li", null, h("bdi", null, i.title), ": ", i.why.map(say).join(". "))))],
    rest.length > 0 && h("ul", { class: "going" }, rest.map((i) => h("li", null, h("span", null, h("bdi", null, i.title), " ", !isDirect(i) && path(i.path)), h("b", null, size(i.size))))),
  ], t(forever ? "clean.forever" : "ui.trash"), forever);
  if (!ok) return;
  const go = async (paths: string[], forever: boolean, sure: Sure = {}) => {
    busy?.(true);
    const out = await attempt(() => call<Outcome[]>("clean", { paths, forever, sure }));
    busy?.(false);
    return out;
  };
  const out = await go(on.map((i) => i.path), forever);
  if (!out) return;
  const gone = await report(out, forever ? "clean.done_forever" : "clean.done_trash", (sure) => go(Object.keys(sure), false, sure), (p) => on.find((i) => i.path === p)?.title);
  gone.forEach((p) => chosen.delete(p));
  return gone;
}
