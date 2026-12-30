import { offload } from "./cloud";
import { show, type Outcome } from "./shell";
import { attempt, base_name, call, confirm, h, path, short, size, t } from "./lib";
import { act, by, figure, isMedia, look, peek, picture, reveal, shoot, sorter } from "./kit";
import { report } from "./cleaning";
import { copyNote, protect } from "./copies";
import { kindsBar, outsideHint, outsideName, type Outside, type Share } from "./charts";

type Rect = { name: string; tag: "system" | "hidden" | null; up: number; depth: number; x: number; y: number; w: number; h: number; size: number; dir: boolean; junk: number; held: boolean };
type MapData = { path: string; size: number; rects: Rect[]; outside: Outside };
type Child = { name: string; size: number; files: number; mtime: number; dir: boolean; denied: boolean; tag?: string };

let current = "";
export const goTo = (p: string) => (current = p);

export function mapPage(root: HTMLElement, home: string, access: () => boolean) {
  current ||= home;
  let data: MapData | undefined;
  let hover = -1;
  let picked = "";
  let turn = 0;
  const canvas = h("canvas", { tabindex: 0, "aria-label": t("nav.map") });
  const crumbs = h("nav", { class: "crumbs" });
  const side = h("aside", { class: "side" });
  const order = sorter<Child>("map", { size: by.size, date: by.date, name: by.name((c) => c.name) }, () => panel(picked || current));
  const stage = h("div", { class: "stage" }, canvas);
  const tip = h("div", { class: "tip maptip", hidden: true });
  stage.append(tip);
  root.replaceChildren(
    h("header", { class: "top", "data-tauri-drag-region": true }, h("div", null, h("h1", { "data-tauri-drag-region": true }, t("nav.map")), h("p", { class: "muted" }, t("hint.map"))),
      h("div", { class: "key" }, h("i", { class: "k2" }), t("map.safe"), h("i", { class: "k1" }), t("map.review"), h("i", { class: "k0" }), t("map.rest"), h("i", { class: "k3" }), t("shield.tag"))),
    h("div", { class: "under-top" }, crumbs),
    h("div", { class: "mapwrap" }, stage, side));

  const full = (i: number): string => {
    if (data!.rects[i].tag) return "#" + data!.rects[i].tag;
    const names: string[] = [];
    for (let j = i; j >= 0; j = data!.rects[j].up) names.unshift(data!.rects[j].name);
    return (data!.path === "/" ? "" : data!.path) + "/" + names.join("/");
  };
  const label = (q: Rect) => (q.tag ? outsideName(q.tag) : q.name || t("map.small"));
  const css = (n: string) => getComputedStyle(document.documentElement).getPropertyValue(n).trim();

  /** Косая штриховка: защищённое видно и там, где не помещаются ни имя, ни замок. */
  function hatch(g: CanvasRenderingContext2D, color: string) {
    const r = window.devicePixelRatio, n = Math.round(8 * r);
    const c = new OffscreenCanvas(n, n), p = c.getContext("2d")!;
    p.strokeStyle = color;
    p.globalAlpha = 0.3;
    p.lineWidth = 1.5 * r;
    for (const d of [-n, 0, n]) { p.beginPath(); p.moveTo(d, n); p.lineTo(d + n, 0); p.stroke(); }
    const out = g.createPattern(c, "repeat")!;
    out.setTransform(new DOMMatrix().scale(1 / r));
    return out;
  }
  const LOCK = new Path2D("M2 5h7v5.500H2zM3.500 5V3.500a2 2 0 0 1 4 0V5");

  function paint() {
    if (!data) return;
    const r = window.devicePixelRatio;
    const g = canvas.getContext("2d")!;
    g.setTransform(r, 0, 0, r, 0, 0);
    g.clearRect(0, 0, canvas.width, canvas.height);
    const shades = [0, 1, 2, 3].map((i) => css(`--m${i}`));
    const [safe, review, ink, inkOn, line] = ["--junk2", "--junk1", "--ink", "--on-junk", "--focus"].map(css);
    const held = hatch(g, ink);
    g.textBaseline = "middle";
    data.rects.forEach((q, i) => {
      g.fillStyle = q.tag ? css(`--${q.tag}`) : q.junk === 2 ? safe : q.junk === 1 ? review : shades[Math.min(q.depth, 3)];
      const [x, y, w, hh] = [q.x + 0.5, q.y + 0.5, q.w - 1, q.h - 1];
      g.beginPath();
      g.roundRect(x, y, w, hh, Math.min(q.depth ? 6 : 10, w / 4, hh / 4));
      g.fill();
      // Внутри защищённой папки штриховка уже есть, второй раз она только темнит.
      const lock = q.held && !(q.up >= 0 && data!.rects[q.up].held);
      if (q.held) { g.fillStyle = held; g.fill(); }
      if (i === hover || (picked && full(i) === picked)) {
        g.strokeStyle = line;
        g.lineWidth = 2;
        g.stroke();
      }
      const name = label(q);
      if (w > 44 && hh > 15) {
        g.fillStyle = q.junk ? inkOn : ink;
        g.font = `${q.dir && q.depth === 0 ? 600 : 400} 11px -apple-system, sans-serif`;
        let s = name;
        const from = lock ? 18 : 5;
        if (lock) {
          g.save();
          g.translate(x + 4, y + 3.5);
          g.strokeStyle = ink;
          g.lineWidth = 1.3;
          g.stroke(LOCK);
          g.restore();
        }
        const room = w - from - 5;
        const full_w = g.measureText(s).width;
        if (full_w > room) s = s.slice(0, Math.max(1, Math.floor((s.length * room) / full_w) - 1)) + "…";
        g.fillText(s, x + from, y + 9.5);
        const z = size(q.size);
        if (g.measureText(s).width + g.measureText(z).width + from + 13 < w) {
          g.globalAlpha = 0.7;
          g.textAlign = "right";
          g.fillText(z, x + w - 5, y + 9.5);
          g.textAlign = "left";
          g.globalAlpha = 1;
        }
      }
    });
  }

  async function load() {
    const mine = ++turn;
    const [w, hh] = [stage.clientWidth, stage.clientHeight];
    if (w < 50 || hh < 50) return;
    const d = await attempt(() => call<MapData>("treemap", { path: current, w, h: hh }));
    if (!d || mine !== turn) return;
    data = d;
    current = d.path;
    hover = -1;
    const r = window.devicePixelRatio;
    canvas.width = w * r;
    canvas.height = hh * r;
    canvas.style.width = w + "px";
    canvas.style.height = hh + "px";
    paint();
    const parts = d.path.split("/").filter(Boolean);
    const up = act("up", t("map.up"), () => enter(current.slice(0, current.lastIndexOf("/")) || "/"));
    up.disabled = d.path === "/";
    crumbs.replaceChildren(up,
      h("button", { class: "link", onclick: () => enter("/") }, t("map.disk")),
      ...parts.flatMap((p, i) => [h("span", { "aria-hidden": "true" }, "›"),
        h("button", { class: "link", onclick: () => enter("/" + parts.slice(0, i + 1).join("/")) }, p)]));
    await panel(picked || d.path);
  }

  /** Блок без содержимого: объясняем, что в нём, и как увидеть больше. */
  async function outsidePanel(tag: "system" | "hidden") {
    const mine = turn;
    const bytes = data?.outside.find((o) => o[0] === tag)?.[1] ?? 0;
    const list = tag === "hidden" ? await call<string[]>("denied").catch(() => []) : [];
    if (mine !== turn) return;
    side.replaceChildren(
      h("h2", null, outsideName(tag)), figure(bytes), h("p", { class: "muted" }, outsideHint(tag)),
      tag === "hidden" && !access() ? h("button", { class: "primary", onclick: () => show("access") }, t("access.open")) : "",
      list.length ? h("h3", null, t("map.denied_list")) : "",
      h("ul", { class: "denied" }, list.map((p) => h("li", null, path(p)))));
  }

  /** Снимок или кадр видео крупно, нажатие открывает быстрый просмотр. */
  const preview = (p: string) => {
    const img = picture(p, false) as HTMLImageElement;
    shoot(img, p, 480);
    return h("button", { class: "frame", title: t("ui.look"), "aria-label": t("ui.look"), onclick: () => peek(p) }, img);
  };

  async function panel(p: string) {
    if (p === "#system" || p === "#hidden") return outsidePanel(p.slice(1) as "system" | "hidden");
    const mine = turn;
    const d = await call<{ kinds: Share[]; children: Child[] }>("inside", { path: p }).catch(() => undefined);
    if (mine !== turn) return;
    if (!d) {
      picked = "";
      return;
    }
    const q = data?.rects.findIndex((_, i) => full(i) === p) ?? -1;
    const bytes = p === data?.path ? data.size : q >= 0 ? data!.rects[q].size : d.kinds.reduce((a, k) => a + k.size, 0);
    const top = d.children[0]?.size || 1;
    const copy = p !== data?.path && p !== "/" ? copyNote(p, () => void load()) : undefined;
    side.replaceChildren(
      h("h2", null, h("bdi", null, p === "/" ? t("map.disk") : base_name(p))),
      figure(bytes),
      isMedia(p) && !d.children.length ? preview(p) : "",
      p.endsWith(".code_sign_clone") ? h("p", null, t("what.sign_clone")) : "",
      copy || "",
      h("div", { class: "row" },
        p !== current && d.children.length > 0 && h("button", { class: "primary", onclick: () => enter(p) }, t("map.open")),
        p !== current && h("button", { onclick: () => trash(p, bytes) }, t("ui.trash")),
        p !== current && act("cloud", t("cloud.send"), () => offload(p, bytes)), p !== current ? [!(q >= 0 && data!.rects[q].held) && act("lock", t("shield.put"), async () => { await protect(p); await load(); }), look(p), reveal(p)] : h("button", { onclick: () => attempt(() => call("reveal", { path: p })) }, t("ui.reveal"))),
      d.children.length > 0 && kindsBar(d.kinds, p === data?.path ? data.outside : []) || "",
      d.children.length > 1 ? h("div", { class: "row between" }, h("h3", null, t("map.inside")), order.el) : "",
      h("ol", { class: "list" }, order.sort([...d.children, ...(p === data?.path ? data.outside : []).map(([tag, bytes]) => ({ name: outsideName(tag), size: bytes, files: 0, mtime: 0, dir: false, denied: false, tag }))]).slice(0, 60).map((c) =>
        h("li", null, h("button", { onclick: () => (c.tag ? select("#" + c.tag) : (c.dir ? enter : select)((p === "/" ? "" : p) + "/" + c.name)) },
          h("bdi", null, c.name), h("span", { class: "n" }, c.denied && !c.size ? t("map.denied") : size(c.size)),
          h("i", { class: "meter", style: { width: Math.min(100, (c.size / top) * 100) + "%", ...(c.tag ? { background: `var(--${c.tag})` } : {}) } }))))));
  }

  const select = (p: string) => { picked = p; paint(); void panel(p); };
  const enter = (p: string) => { picked = ""; current = p; void load(); };

  async function trash(p: string, bytes: number) {
    const ok = await confirm(t("map.trash_title", { name: base_name(p) }),
      [h("p", null, path(p)), h("p", null, t("clean.trash_note", { size: size(bytes) }))], t("ui.trash"));
    if (!ok) return;
    const go = async (sure = {}) => { const o = await attempt(() => call<Outcome>("trash_path", { path: p, sure })); return o && [o]; };
    const out = await go();
    if (out && (await report(out, "clean.done_trash", go)).length) {
      picked = "";
      void load();
    }
  }

  const at = (e: MouseEvent): number => {
    const b = canvas.getBoundingClientRect();
    const [x, y] = [e.clientX - b.left, e.clientY - b.top];
    let best = -1;
    data?.rects.forEach((q, i) => { if (x >= q.x && x < q.x + q.w && y >= q.y && y < q.y + q.h) best = i; });
    return best;
  };
  canvas.addEventListener("mousemove", (e) => {
    const i = at(e);
    if (i !== hover) { hover = i; paint(); }
    tip.hidden = i < 0;
    if (i < 0) return;
    const q = data!.rects[i];
    tip.replaceChildren(h("b", null, size(q.size)), h("bdi", { dir: "ltr" }, q.name ? short(full(i)) : label(q)), q.held ? h("span", null, t("shield.tag")) : "");
    const b = canvas.getBoundingClientRect();
    // У края подсказка переходит на другую сторону курсора: если её просто сдвинуть, она окажется под ним.
    const beside = (at: number, own: number, room: number, gap: number) => Math.max(4, at + gap + own > room - 4 ? at - gap - own : at + gap);
    tip.style.left = beside(e.clientX - b.left, tip.offsetWidth, b.width, 14) + "px";
    tip.style.top = beside(e.clientY - b.top, tip.offsetHeight, b.height, 16) + "px";
  });
  canvas.addEventListener("mouseleave", () => { hover = -1; tip.hidden = true; paint(); });
  canvas.addEventListener("click", (e) => { const i = at(e); if (i >= 0 && (data!.rects[i].name || data!.rects[i].tag)) select(full(i)); });
  canvas.addEventListener("dblclick", (e) => {
    let i = at(e);
    while (i >= 0 && !data!.rects[i].dir) i = data!.rects[i].up;
    if (i >= 0) enter(full(i));
  });
  canvas.addEventListener("keydown", (e) => {
    if (e.key === "Backspace" || e.key === "Escape") enter(current.slice(0, current.lastIndexOf("/")) || "/");
  });
  let wait = 0;
  let seen = "";
  const ro = new ResizeObserver(() => {
    const now = `${stage.clientWidth}x${stage.clientHeight}`;
    if (now === seen) return;
    seen = now;
    clearTimeout(wait);
    wait = window.setTimeout(load, 60);
  });
  seen = `${stage.clientWidth}x${stage.clientHeight}`;
  void load();
  ro.observe(stage);
  const scheme = matchMedia("(prefers-color-scheme: dark)");
  scheme.addEventListener("change", paint);
  return { refresh: load, close: () => { ro.disconnect(); scheme.removeEventListener("change", paint); turn++; } };
}
