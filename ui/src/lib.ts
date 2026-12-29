import { invoke } from "@tauri-apps/api/core";
import { productName as APP } from "../../src-tauri/tauri.conf.json";

export { APP };

export type Msg = { code: string; args?: Record<string, string> };
type Dict = Record<string, string>;

const files = import.meta.glob<Dict>("../../locales/*.json", { import: "default" });
export const LANGS: Record<string, string> = {
  en: "English", ru: "Русский", es: "Español", zh: "简体中文", fr: "Français", de: "Deutsch",
  pt: "Português (Brasil)", ja: "日本語", ko: "한국어", it: "Italiano", tr: "Türkçe",
  hi: "हिन्दी", ar: "العربية",
};
let dict: Dict = {};
let base: Dict = {};
export let lang = "en";
let loc = "en";

export async function loadLang(code: string) {
  const get = (c: string) => files[`../../locales/${c}.json`]();
  [base, dict] = await Promise.all([get("en"), get(code)]);
  lang = code;
  loc = ({ zh: "zh-CN", pt: "pt-BR", ar: "ar-u-nu-latn" } as Dict)[code] ?? code;
  document.documentElement.lang = code;
  document.documentElement.dir = code === "ar" ? "rtl" : "ltr";
}

export function t(key: string, args: Record<string, string | number> = {}): string {
  let s = (dict[key] ?? base[key] ?? key).replaceAll("{app}", APP);
  for (const [k, v] of Object.entries(args)) s = s.replaceAll(`{${k}}`, String(v));
  return s;
}
export const say = (m: Msg | unknown): string => {
  const x = m as Msg;
  return x?.code ? t(x.code, x.args) : String(m);
};

export const num = (n: number, d = 0) =>
  new Intl.NumberFormat(loc, { maximumFractionDigits: d }).format(n);
export function size(b: number): string {
  const [v, u] =
    b >= 1e12 ? [b / 1e12, "tb"] : b >= 1e9 ? [b / 1e9, "gb"] : b >= 1e6 ? [b / 1e6, "mb"] : [b / 1e3, "kb"];
  return `${num(v, v < 10 && b >= 1e9 ? 1 : 0)}\u00a0${t("unit." + u)}`;
}
export const delta = (b: number) => (b > 0 ? "+" : b < 0 ? "−" : "") + size(Math.abs(b));
export const date = (ts: number, o: Intl.DateTimeFormatOptions = { day: "numeric", month: "short" }) =>
  new Intl.DateTimeFormat(loc, o).format(ts * 1000);
/** Длительность одной крупной единицей: «40 с», «6 мин», «2 ч». */
export function span(sec: number): string {
  const [v, unit] = sec < 60 ? [Math.max(1, sec), "second"] : sec < 3600 ? [sec / 60, "minute"] : [sec / 3600, "hour"];
  return new Intl.NumberFormat(loc, { style: "unit", unit, unitDisplay: "short", maximumFractionDigits: unit === "hour" && v < 10 ? 1 : 0 }).format(v);
}
export function ago(ts: number): string {
  if (!ts) return "—";
  const s = Date.now() / 1000 - ts;
  const f = new Intl.RelativeTimeFormat(loc, { numeric: "auto" });
  if (s < 3600) return f.format(-Math.max(0, Math.round(s / 60)), "minute");
  if (s < 86400) return f.format(-Math.round(s / 3600), "hour");
  if (s < 86400 * 45) return f.format(-Math.round(s / 86400), "day");
  if (s < 86400 * 365) return f.format(-Math.round(s / 86400 / 30), "month");
  return f.format(-Math.round(s / 86400 / 365), "year");
}

type Kid = Node | string | number | null | undefined | false | Kid[];
type Props = Record<string, unknown>;
/** Создаёт элемент. Имена файлов попадают только в текстовые узлы, поэтому разметку не ломают. */
export function h<K extends keyof HTMLElementTagNameMap>(tag: K, props?: Props | null, ...kids: Kid[]): HTMLElementTagNameMap[K];
export function h(tag: string, props?: Props | null, ...kids: Kid[]): HTMLElement {
  const e = document.createElement(tag);
  apply(e, props, kids);
  return e;
}
export function s(tag: string, props?: Props | null, ...kids: Kid[]): SVGElement {
  const e = document.createElementNS("http://www.w3.org/2000/svg", tag);
  apply(e, props, kids);
  return e;
}
function apply(e: Element, props: Props | null | undefined, kids: Kid[]) {
  for (const [k, v] of Object.entries(props ?? {})) {
    if (v === undefined || v === null || v === false) continue;
    if (k.startsWith("on")) e.addEventListener(k.slice(2), v as EventListener);
    else if (k === "style" && typeof v === "object") {
      for (const [p, x] of Object.entries(v as Dict)) (e as HTMLElement).style.setProperty(p, String(x));
    } else if (k in e && typeof v === "boolean") (e as unknown as Props)[k] = v;
    else if (k === "value") (e as HTMLInputElement).value = String(v);
    else e.setAttribute(k, String(v));
  }
  const add = (k: Kid): void => {
    if (Array.isArray(k)) k.forEach(add);
    else if (k instanceof Node) e.append(k);
    else if (k !== null && k !== undefined && k !== false) e.append(String(k));
  };
  add(kids);
}

export const call = <T>(cmd: string, args?: Record<string, unknown>) => invoke<T>(cmd, args);
export const base_name = (p: string) => p.split("/").filter(Boolean).pop() ?? "/";
export let home = "";
export const setHome = (p: string) => (home = p);
export const short = (p: string) => (home && (p === home || p.startsWith(home + "/")) ? "~" + p.slice(home.length) : p);
export const path = (p: string) => h("bdi", { class: "path", dir: "ltr", title: p }, short(p));

export function toast(text: string, bad = false) {
  const e = h("div", { class: "toast" + (bad ? " bad" : ""), role: "status" }, text);
  document.body.append(e);
  setTimeout(() => e.remove(), bad ? 7000 : 4000);
}
export async function attempt<T>(f: () => Promise<T>): Promise<T | undefined> {
  try {
    return await f();
  } catch (e) {
    toast(say(e), true);
    return undefined;
  }
}

export function confirm(title: string, body: Kid, ok: string, danger = false): Promise<boolean> {
  return new Promise((done) => {
    const d = h("dialog", { "aria-label": title },
      h("h2", null, title), h("div", { class: "dbody" }, body),
      h("div", { class: "row end" },
        h("button", { onclick: () => d.close() }, t("ui.cancel")),
        h("button", { class: danger ? "danger" : "primary", onclick: () => d.close("ok") }, ok)));
    d.addEventListener("close", () => { d.remove(); done(d.returnValue === "ok"); });
    document.body.append(d);
    d.showModal();
  });
}
