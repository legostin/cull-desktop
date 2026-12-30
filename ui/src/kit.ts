/** Общие детали всех экранов: значки, строки списков, сортировка, пустые состояния. */
import { attempt, base_name, call, h, path, s, say, size, t, type Msg } from "./lib";

const ICONS = {
  home: "M4 15a8 8 0 1 1 16 0M12 15l3.5-4.5M4 19h16",
  changes: "M7 20V5M3.5 8.5 7 5l3.5 3.5M17 4v15M13.5 15.5 17 19l3.5-3.5",
  map: "M4 5.5A1.5 1.5 0 0 1 5.5 4h13A1.5 1.5 0 0 1 20 5.5v13a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 18.5zM13 4v16M13 11h7",
  clean: "M11 3l1.9 5.1L18 10l-5.1 1.9L11 17l-1.9-5.1L4 10l5.1-1.9zM18.5 15l.9 2.1 2.1.9-2.1.9-.9 2.1-.9-2.1-2.1-.9 2.1-.9z",
  agents: "M6 9.5A1.5 1.5 0 0 1 7.5 8h9A1.5 1.5 0 0 1 18 9.5v8a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 6 17.5zM12 8V4.5M9.5 12.5v2M14.5 12.5v2M3 12v3.5M21 12v3.5",
  apps: "M4 5h6v6H4zM14 5h6v6h-6zM4 15h6v5H4zM14 15h6v5h-6z",
  repos: "M7 8v8M7 16a2 2 0 1 0 0 4 2 2 0 0 0 0-4M7 4a2 2 0 1 0 0 4 2 2 0 0 0 0-4M17 4a2 2 0 1 0 0 4 2 2 0 0 0 0-4M17 8c0 4.5-10 3-10 8",
  folders: "M3.5 7A1.5 1.5 0 0 1 5 5.5h4l2 2.5h8A1.5 1.5 0 0 1 20.500 9.500v8A1.500 1.500 0 0 1 19 19H5a1.500 1.500 0 0 1-1.500-1.500zM8 15.500l2.500-2.500 2 1.500 3.500-3.500",
  settings: "M4 7h8M17 7h3M4 17h3M12 17h8M14.500 4.500v5M9.500 14.500v5",
  trash: "M5 7h14M9.500 7V4.500h5V7M7 7l.8 12.500h8.400L17 7M10.500 10.500v5.500M13.500 10.500v5.500",
  finder: "M3.500 7A1.500 1.500 0 0 1 5 5.500h4l2 2.500h8a1.500 1.500 0 0 1 1.500 1.500v8A1.500 1.500 0 0 1 19 19H5a1.500 1.500 0 0 1-1.500-1.500z",
  cloud: "M7 18a4 4 0 0 1-.6-7.950 5.500 5.500 0 0 1 10.700-1.200A4.600 4.600 0 0 1 17 18zM12 15.500V10.500M10 12.300l2-2 2 2",
  info: "M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16M12 11v5M12 8v.2",
  close: "M7 7l10 10M17 7L7 17",
  chart: "M4 19h16M5 15l4-4 3.500 3L19 7",
  bell: "M6.500 16.500V11a5.500 5.500 0 0 1 11 0v5.500l1.500 1.500H5zM10 20.500h4",
  back: "M14.500 6l-6 6 6 6",
  up: "M12 19V6M7 11l5-5 5 5",
  down: "M12 5v13M7 13l5 5 5-5",
  disk: "M5 13l2-7.500h10L19 13M5 13h14v5.500H5zM15.500 15.800h.5",
  build: "M14.500 5.500a4 4 0 0 0-5 5L4 16v4h4l5.500-5.500a4 4 0 0 0 5-5l-2.500 2.500-3-.500-.500-3z",
  cache: "M20 12a8 8 0 1 1-2.500-5.800M20 4v4h-4",
  doc: "M7 3.500h6.500L18 8v12.500H7zM13.500 3.500V8H18",
  copies: "M9 9h10.500v10.500H9zM15 9V4.500H4.500V15H9",
  clock: "M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16M12 8v4.500l3 2",
  lock: "M6.500 11h11v8.500h-11zM9 11V8a3 3 0 0 1 6 0v3",
  chip: "M7 7h10v10H7zM10 3.500V7M14 3.500V7M10 17v3.500M14 17v3.500M3.500 10H7M3.500 14H7M17 10h3.500M17 14h3.500",
  photo: "M4 5.500h16v13H4zM4 15.500l4.500-4 4 3.500 3-2.500 4.500 4M15.500 9h.010",
  data: "M5 6.500c0-1.700 3.100-3 7-3s7 1.300 7 3-3.100 3-7 3-7-1.300-7-3M5 6.500v11c0 1.700 3.100 3 7 3s7-1.300 7-3v-11M5 12c0 1.700 3.100 3 7 3s7-1.300 7-3",
  screen: "M3.500 5h17v11h-17zM9 20h6M12 16v4",
  search: "M10.500 4.500a6 6 0 1 0 0 12 6 6 0 0 0 0-12M15 15l5 5",
  eye: "M3 12c2.200-4 5.300-6 9-6s6.800 2 9 6c-2.200 4-5.300 6-9 6s-6.800-2-9-6M12 9.500a2.500 2.500 0 1 0 0 5 2.500 2.500 0 0 0 0-5",
  ship: "M3.500 13h17l-2 5.500h-13zM6 13V9h12v4M9.500 9V5.500h5V9",
  phone: "M8 3.500h8v17H8zM11 18h2",
} as const;
export type Glyph = keyof typeof ICONS;

export const glyph = (g: Glyph) => s("svg", { viewBox: "0 0 24 24", class: "ico", "aria-hidden": "true" }, s("path", { d: ICONS[g] }));

/** Значок раздела или вида находки в цветной плашке. */
export const badge = (g: Glyph, color: string) => h("span", { class: "badge", style: { "--tint": color } }, glyph(g));

const pictures = new Map<string, Promise<string>>();
/** Настоящий системный значок: у программы свой, у папок и файлов по расширению. */
export function picture(p: string, dir = true): HTMLElement {
  const app = p.endsWith(".app");
  const key = app ? p : dir ? "folder" : "." + (base_name(p).includes(".") ? base_name(p).split(".").pop()!.toLowerCase() : "");
  const img = h("img", { class: "pic", alt: "", width: 28, height: 28 });
  if (!pictures.has(key)) pictures.set(key, call<string>("icon", { key }).catch(() => ""));
  void pictures.get(key)!.then((src) => { if (src && !img.classList.contains("shot")) img.src = src; });
  if (!dir && isMedia(p)) shoot(img, p, 64);
  return img;
}

export const isMedia = (p: string) => /\.(jpe?g|png|gif|hei[cf]|webp|tiff?|bmp|raw|cr[23]|nef|arw|dng|avif|svg|psd|mp4|mov|m4v|mkv|avi|webm|mpe?g|mts|m2ts|mp3|m4a|m4b|flac)$/i.test(p);

/** Миниатюры: делаем только для строк на экране и не больше четырёх сразу, чтобы не нагружать диск. */
const shots = new Map<string, string | null>();
const queue: (() => Promise<void>)[] = [];
let busy = 0;
const pump = () => {
  while (busy < 4 && queue.length) {
    busy++;
    void queue.shift()!().finally(() => { busy--; pump(); });
  }
};
const waits = new WeakMap<Element, () => void>();
const near = new IntersectionObserver((all) => all.forEach((e) => {
  if (!e.isIntersecting) return;
  near.unobserve(e.target);
  waits.get(e.target)?.();
}), { rootMargin: "120px" });

/** Ставит в картинку миниатюру, когда та покажется на экране. Не вышло: остаётся значок. */
export function shoot(img: HTMLImageElement, p: string, side: number) {
  const key = side + p;
  const put = () => { const src = shots.get(key); if (src) { img.classList.add("shot"); img.src = src; } };
  if (shots.has(key)) return put();
  waits.set(img, () => {
    queue.push(async () => {
      // Пока очередь дошла, человек мог уйти на другую страницу.
      if (!img.isConnected) return;
      if (!shots.has(key)) shots.set(key, await call<string | null>("thumb", { path: p, side }).catch(() => null));
      if (shots.size > 400) shots.delete(shots.keys().next().value!);
      put();
    });
    pump();
  });
  near.observe(img);
}

/** Кнопка из одного значка: подпись видна при наведении и слышна в VoiceOver. */
export const act = (g: Glyph, label: string, go: () => unknown) =>
  h("button", { class: "icon", title: label, "aria-label": label, onclick: (e: Event) => { e.stopPropagation(); void go(); } }, glyph(g));
export const reveal = (p: string) => act("finder", t("ui.reveal"), () => attempt(() => call("reveal", { path: p })));

/** Быстрый просмотр, как в Finder. То же делает пробел над строкой. */
export const peek = (p: string) => attempt(() => call("look", { path: p }));
export const look = (p: string) => act("eye", t("ui.look"), () => peek(p));

type Kid = Node | string | false | null | undefined;
type Entry = {
  lead?: Kid; pic?: Kid; name: Kid; tag?: Kid | Kid[]; at?: string; note?: Kid | Kid[]; meta?: Kid | Kid[];
  size: number | string; part?: number; under?: Kid; acts?: Kid[]; open?: () => unknown; dim?: boolean; more?: Kid;
};
/** Строка списка. Колонки общие на весь список, поэтому размеры и кнопки всегда стоят ровно. */
export function entry(e: Entry): HTMLLIElement {
  const name = h("div", { class: "what" },
    h("div", { class: "name" }, e.open ? h("button", { class: "plain", onclick: e.open }, h("bdi", null, e.name)) : h("b", null, h("bdi", null, e.name)), e.tag),
    e.at !== undefined && path(e.at), e.note && h("p", { class: "note" }, e.note));
  return h("li", { class: "entry" + (e.dim ? " dim" : ""), "data-path": e.at?.startsWith("/") ? e.at : undefined },
    h("span", { class: "lead" }, e.lead), h("span", { class: "lead" }, e.pic), name,
    h("div", { class: "meta" }, e.meta),
    h("div", { class: "bytes" }, h("b", null, typeof e.size === "number" ? size(e.size) : e.size), e.part !== undefined && h("i", { class: "part", style: { "--v": Math.max(0.02, Math.min(1, e.part)) } }), e.under),
    h("div", { class: "acts" }, (e.acts ?? []).filter(Boolean) as Node[]), e.more && h("div", { class: "more" }, e.more));
}
export const listing = (rows: (Node | false | null | undefined)[], label?: string) => h("ul", { class: "listing", "aria-label": label }, rows.filter(Boolean) as Node[]);

/** Раздел страницы: заголовок, пояснение и содержимое на общей подложке. */
export const group = (title: Kid, hint: Kid, body: Kid[], extra?: Kid) =>
  h("section", { class: "group" },
    (title || extra) && h("header", null, h("div", null, title && h("h2", null, title), hint && h("p", { class: "muted" }, hint)), extra),
    h("div", { class: "sheet" }, body));

export const blank = (g: Glyph, title: string, hint?: Kid, button?: Kid) =>
  h("div", { class: "blank" }, badge(g, "var(--muted)"), h("h2", null, title), hint && h("p", { class: "muted" }, hint), button);

export const waiting = (text?: string) =>
  h("div", { class: "sheet ghost", "aria-busy": "true", role: "status" }, text && h("p", { class: "muted" }, text), Array.from({ length: 5 }, () => h("i")));

/** Загружает страницу, а при ошибке говорит о ней и предлагает повторить. */
export async function guard(body: HTMLElement, load: () => Promise<unknown>) {
  try {
    await load();
  } catch (e) {
    body.replaceChildren(blank("disk", say(e as Msg), undefined, h("button", { onclick: () => guard(body, load) }, t("ui.retry"))));
  }
}

type Order<T> = Record<string, (a: T, b: T) => number>;
export const by = {
  size: <T extends { size: number }>(a: T, b: T) => b.size - a.size,
  date: <T extends { mtime: number }>(a: T, b: T) => b.mtime - a.mtime,
  name: (f: (x: any) => string) => (a: unknown, b: unknown) => f(a).localeCompare(f(b), undefined, { numeric: true, sensitivity: "base" }),
};
/** Выбор порядка. Запоминается отдельно для каждого списка. */
export function sorter<T>(key: string, orders: Order<T>, changed: () => unknown) {
  const names = Object.keys(orders);
  let [on, back] = (localStorage.getItem("sort." + key) ?? names[0]).split("-");
  if (!names.includes(on)) on = names[0];
  const pick = h("select", { "aria-label": t("sort.by"), onchange: () => { on = pick.value; back = ""; keep(); } }, names.map((n) => h("option", { value: n }, t("sort." + n))));
  pick.value = on;
  const flip = h("button", { class: "icon", title: t("sort.flip"), "aria-label": t("sort.flip"), onclick: () => { back = back ? "" : "back"; keep(); } });
  const face = () => { flip.replaceChildren(glyph(back ? "up" : "down")); flip.setAttribute("aria-pressed", String(!!back)); };
  const keep = () => { localStorage.setItem("sort." + key, back ? on + "-back" : on); face(); void changed(); };
  face();
  return {
    el: h("div", { class: "sorter" }, h("span", { class: "muted" }, t("sort.by")), pick, flip),
    sort: (v: readonly T[]) => [...v].sort((a, b) => (back ? -1 : 1) * orders[on](a, b)),
  };
}

/** Крупное число: единица измерения мельче самого числа. */
export function figure(b: number, sign = "") {
  const [v, unit] = size(b).split("\u00a0");
  return h("span", { class: "figure" }, sign + v, h("small", null, "\u00a0" + unit));
}

export function seg<V extends string | number>(values: readonly V[], now: V, label: (v: V) => string, pick: (v: V) => unknown) {
  const e = h("div", { class: "seg", role: "group" });
  const draw = (v: V) => e.replaceChildren(...values.map((x) => h("button", { "aria-pressed": String(x === v), onclick: () => { draw(x); void pick(x); } }, label(x))));
  draw(now);
  return e;
}
