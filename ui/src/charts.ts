import { ago, date, h, num, s, size, t } from "./lib";

export type Point = { ts: number; value: number };
export type Share = { kind: string; size: number };

/** Виды содержимого, собранные в восемь групп. Цвет закреплён за группой, порядок постоянный. */
const GROUPS: [string, string[]][] = [
  ["dev", ["code", "git", "deps", "build"]],
  ["media", ["image", "video", "audio", "design", "three_d"]],
  ["apps", ["app", "binary"]],
  ["docs", ["document", "data", "font"]],
  ["models", ["ai_model"]],
  ["archives", ["archive", "disk_image"]],
  ["databases", ["database"]],
  ["caches", ["cache", "log"]],
];

export type Outside = ["system" | "hidden", number][];
/** Место вне дерева: тома macOS и папки без доступа. */
export const outsideName = (tag: string) => t(tag === "system" ? "map.system" : "home.unseen");
export const outsideHint = (tag: string) => t(tag === "system" ? "map.system_hint" : "home.unseen_hint");

/** Имя и состав одного цвета полоски. */
export const partName = (key: string) =>
  key === "other" ? t("kind.other") : key === "free" ? t("home.free") : key === "system" || key === "hidden" ? outsideName(key) : t("group." + key);
export const partKinds = (key: string) => GROUPS.find((g) => g[0] === key)?.[1] ?? ["other"];
export type Pick = { on: string; go: (key: string) => void };

/** Раскрыта ли легенда: страница перерисовывается, а выбор человека остаётся. */
let legendOpen = false;

export function kindsBar(kinds: Share[], outside: Outside = [], free = 0, open = true, pick?: Pick): HTMLElement {
  const by = new Map(kinds.map((k) => [k.kind, k.size]));
  const parts = GROUPS.map(([g, ks], i) => ({
    key: g,
    name: t("group." + g),
    size: ks.reduce((a, k) => a + (by.get(k) ?? 0), 0),
    color: `var(--c${i + 1})`,
    detail: ks.filter((k) => by.get(k)).sort((a, b) => by.get(b)! - by.get(a)!)
      .map((k) => `${t("kind." + k)} ${size(by.get(k)!)}`).join(" · "),
  }));
  parts.push({ key: "other", name: t("kind.other"), size: by.get("other") ?? 0, color: "var(--other)", detail: "" });
  for (const [tag, bytes] of outside) parts.push({ key: tag, name: outsideName(tag), size: bytes, color: `var(--${tag})`, detail: outsideHint(tag) });
  if (free > 0) parts.push({ key: "free", name: t("home.free"), size: free, color: "var(--free)", detail: "" });
  const total = parts.reduce((a, p) => a + p.size, 0) || 1;
  const live = parts.filter((p) => p.size / total > 0.001);
  const tip = h("div", { class: "tip", hidden: true });
  const press = (p: (typeof parts)[number], at: string) => ({
    type: "button", "data-part": at + p.key, "aria-expanded": String(pick?.on === p.key), "aria-label": `${p.name}, ${size(p.size)}`, onclick: () => pick?.go(p.key),
  });
  const bar = h("div", { class: "bar" + (pick?.on ? " some" : ""), "aria-hidden": pick ? undefined : "true" }, live.map((p) => {
    const e = h(pick ? "button" : "i", { ...(pick ? press(p, "bar-") : {}), style: { "flex-grow": p.size / total, background: p.color } }) as HTMLElement;
    e.addEventListener("pointerenter", () => {
      tip.replaceChildren(h("b", null, `${p.name} · ${size(p.size)}`), p.detail && h("span", null, p.detail), pick && pick.on !== p.key ? h("span", { class: "do" }, t("bar.open")) : "");
      tip.hidden = false;
      const x = e.offsetLeft + e.offsetWidth / 2 - tip.offsetWidth / 2;
      tip.style.left = `${Math.max(0, Math.min(x, bar.offsetWidth - tip.offsetWidth))}px`;
    });
    return e;
  }));
  bar.addEventListener("pointerleave", () => (tip.hidden = true));
  const list = h("ul", { class: "legend" }, live.map((p) => {
    const kids = [h("i", { style: { background: p.color } }), h("span", null, p.name), h("b", null, size(p.size))];
    return h("li", { title: p.detail }, pick ? h("button", press(p, "legend-"), kids) : kids);
  }));
  return h("div", { class: "kinds" }, h("div", { class: "barwrap" }, bar, tip),
    open ? list : h("details", { class: "fold", open: legendOpen, ontoggle: (e: Event) => { legendOpen = (e.target as HTMLDetailsElement).open; } },
      h("summary", null, t("bar.legend")), list));
}

function ticks(lo: number, hi: number, n: number): number[] {
  const raw = (hi - lo) / n || 1;
  const p = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 5, 10].map((m) => m * p).find((x) => x >= raw)!;
  const out = [];
  for (let v = Math.ceil(lo / step) * step; v <= hi + step * 0.001; v += step) out.push(v);
  return out;
}

/** Линия объёма во времени с подсказкой под курсором и таблицей. */
export function lineChart(pts: Point[], label: string, height = 190): HTMLElement {
  const box = h("div", { class: "chart", role: "img", "aria-label": label });
  if (pts.length < 2) {
    box.append(h("p", { class: "muted empty" }, t("chart.empty")));
    return box;
  }
  const tip = h("div", { class: "tip", hidden: true });
  const draw = () => {
    const w = box.clientWidth;
    if (!w) return;
    const [L, R, T, B] = [62, 12, 10, 24];
    const vs = pts.map((p) => p.value);
    let [lo, hi] = [Math.min(...vs), Math.max(...vs)];
    const pad = Math.max((hi - lo) * 0.15, hi * 0.005, 1e6);
    [lo, hi] = [Math.max(0, lo - pad), hi + pad];
    const [t0, t1] = [pts[0].ts, pts[pts.length - 1].ts];
    const X = (ts: number) => L + ((ts - t0) / (t1 - t0 || 1)) * (w - L - R);
    const Y = (v: number) => T + (1 - (v - lo) / (hi - lo)) * (height - T - B);
    // Разрыв, когда компьютер был выключен, рисуем прямой: значения между точками неизвестны.
    const d = pts.map((p, i) => `${i ? "L" : "M"}${X(p.ts).toFixed(1)} ${Y(p.value).toFixed(1)}`).join("");
    const span = t1 - t0;
    const fmt: Intl.DateTimeFormatOptions = span < 2 * 86400 ? { hour: "numeric", minute: "2-digit" } : { day: "numeric", month: "short" };
    const xs = Math.max(2, Math.min(6, Math.floor(w / 130)));
    const yt = ticks(lo, hi, 4);
    const digits = yt.length > 1 && yt[1] - yt[0] < 1e9 ? 1 : 0;
    const unit = hi >= 1e9 ? 1e9 : 1e6;
    const cross = s("line", { class: "cross", y1: T, y2: height - B, visibility: "hidden" });
    const dot = s("circle", { class: "dot", r: 4, visibility: "hidden" });
    const last = pts[pts.length - 1];
    const svg = s("svg", { width: w, height, viewBox: `0 0 ${w} ${height}` },
      yt.map((v) => [
        s("line", { class: "grid", x1: L, x2: w - R, y1: Y(v), y2: Y(v) }),
        s("text", { x: L - 8, y: Y(v) + 4, "text-anchor": "end" }, `${num(v / unit, digits)} ${t(unit === 1e9 ? "unit.gb" : "unit.mb")}`),
      ]),
      Array.from({ length: xs }, (_, i) => {
        const ts = t0 + (span * i) / (xs - 1);
        return s("text", { x: X(ts), y: height - 6, "text-anchor": i === 0 ? "start" : i === xs - 1 ? "end" : "middle" }, date(ts, fmt));
      }),
      s("path", { class: "area", d: `${d}L${X(t1)} ${height - B}L${X(t0)} ${height - B}Z` }),
      s("path", { class: "line", d }), cross,
      s("circle", { class: "dot", r: 4, cx: X(last.ts), cy: Y(last.value) }), dot);
    const move = (e: PointerEvent) => {
      const x = e.clientX - box.getBoundingClientRect().left;
      let best = 0;
      pts.forEach((p, i) => { if (Math.abs(X(p.ts) - x) < Math.abs(X(pts[best].ts) - x)) best = i; });
      const p = pts[best];
      const px = X(p.ts);
      for (const [k, v] of [["x1", px], ["x2", px], ["visibility", "visible"]] as const) cross.setAttribute(k, String(v));
      for (const [k, v] of [["cx", px], ["cy", Y(p.value)], ["visibility", "visible"]] as const) dot.setAttribute(k, String(v));
      tip.hidden = false;
      tip.replaceChildren(h("b", null, size(p.value)), h("span", null, date(p.ts, { day: "numeric", month: "short", hour: "numeric", minute: "2-digit" })));
      tip.style.left = `${Math.min(Math.max(px - tip.offsetWidth / 2, 0), w - tip.offsetWidth)}px`;
    };
    svg.addEventListener("pointermove", move as EventListener);
    svg.addEventListener("pointerleave", () => {
      tip.hidden = true;
      cross.setAttribute("visibility", "hidden");
      dot.setAttribute("visibility", "hidden");
    });
    box.replaceChildren(svg, tip);
  };
  new ResizeObserver(draw).observe(box);
  const step = Math.max(1, Math.floor(pts.length / 20));
  return h("div", null, box,
    h("details", { class: "table" }, h("summary", null, t("chart.table")),
      h("table", null, pts.filter((_, i) => i % step === 0 || i === pts.length - 1).map((p) =>
        h("tr", null, h("td", null, date(p.ts, { dateStyle: "medium", timeStyle: "short" })), h("td", { class: "n" }, size(p.value)))))));
}

export function spark(pts: Point[]): SVGElement {
  const [w, H] = [220, 44];
  const vs = pts.map((p) => p.value);
  const [lo, hi] = [Math.min(...vs), Math.max(...vs)];
  const [a, b] = [pts[0]?.ts ?? 0, pts[pts.length - 1]?.ts ?? 1];
  const d = pts.map((p, i) => `${i ? "L" : "M"}${(((p.ts - a) / (b - a || 1)) * (w - 8) + 4).toFixed(1)} ${(H - 5 - ((p.value - lo) / (hi - lo || 1)) * (H - 10)).toFixed(1)}`).join("");
  return s("svg", { class: "spark", viewBox: `0 0 ${w} ${H}`, "aria-hidden": "true" }, pts.length > 1 && s("path", { class: "line", d }));
}

export { ago };
