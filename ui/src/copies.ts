/** Где ещё есть копия и защищено ли место от удаления. */
import { attempt, base_name, call, date, h, say, t, toast, type Msg } from "./lib";
import type { Settings } from "./shell";

type Copies = { level: "yes" | "maybe" | "sync" | "no"; list: Msg[] };
type Answer = [Copies, Msg | null];

/** Ответы помним, пока открыто окно: программа спрашивает git и macOS о каждом пути. */
const known = new Map<string, Promise<Answer>>();
export const forget = () => known.clear();
let line: Promise<unknown> = Promise.resolve();
const ask = (p: string, mtime = 0) => {
  const key = p + "|" + mtime;
  if (!known.has(key)) {
    // По одному, чтобы длинный список не запускал сотню git сразу.
    const one = line.then(() => call<Answer>("copies", { path: p }));
    line = one.catch(() => {});
    known.set(key, one);
    one.catch(() => known.delete(key));
  }
  return known.get(key)!;
};
const text = (m: Msg) => (m.args?.ts ? t(m.code, { date: date(+m.args.ts) }) : say(m));

const seen = new IntersectionObserver((all) => all.forEach((e) => {
  if (!e.isIntersecting) return;
  seen.unobserve(e.target);
  const tag = e.target as HTMLElement, p = tag.dataset.path!;
  ask(p, +tag.dataset.mtime!).then(([c, held]) => {
    tag.textContent = t(held ? "shield.tag" : "copy.tag_" + c.level);
    tag.title = [held && say(held), ...c.list.map(text)].filter(Boolean).join(". ");
    tag.className = "tag copy " + (held ? "held" : c.level);
  }).catch(() => tag.remove());
}));

/** Пометка в строке списка. Спрашивает только тогда, когда строка видна. */
export function copyTag(p: string, mtime: number) {
  const tag = h("span", { class: "tag copy wait", "data-path": p, "data-mtime": mtime }, "\u00a0");
  seen.observe(tag);
  return tag;
}

/** То же словами, для подробностей об одной папке. */
export function copyNote(p: string) {
  const box = h("p", { class: "copynote" }, "\u00a0");
  ask(p).then(([c, held]) => box.replaceChildren(...[held, ...c.list].filter((m): m is Msg => !!m).map((m) => h("span", { class: m === held ? "held" : c.level }, text(m)))))
    .catch(() => box.remove());
  return box;
}

/** Добавляет папку в защищённые. */
export async function protect(p: string) {
  const s = await attempt(() => call<Settings>("settings"));
  if (!s) return;
  const own = [...new Set([...s.shield.own, p])];
  if ((await attempt(async () => { await call("set_shield", { shield: { ...s.shield, own } }); return true; }))) {
    forget();
    toast(t("shield.done", { name: base_name(p) }));
  }
}
