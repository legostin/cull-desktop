/** Что стоит за одним цветом полоски на обзоре: от крупного к мелкому. */
import { offload } from "./cloud";
import { partKinds, partName, type Outside } from "./charts";
import { act, by, entry, group, isMedia, listing, look, peek, picture, reveal, seg, shoot, sorter } from "./kit";
import { ago, base_name, call, h, path, size, t } from "./lib";
import { openAccess } from "./shell";

type Piece = { path: string; size: number; mtime: number; dir: boolean; loose: boolean };
export type Ways<I> = { map: (p: string) => void; safe: (p: string) => I[]; sum: (v: I[]) => number; clean: (v: I[]) => unknown };
type State = { outside: Outside; free: number; access: boolean };

const SHOWN = 12;

export function slicePanel<I>(at: HTMLElement, ways: Ways<I>, close: () => void) {
  let turn = 0;
  let all = false;
  let last = "";
  /** Медиа удобнее смотреть самими снимками, а не папками. */
  let shots = true;
  let again = () => {};
  const order = sorter<Piece>("slice", { size: by.size, date: by.date, name: by.name((p) => base_name(p.path)) }, () => again());
  const line = (name: string, bytes: number, total: number) => entry({ name, size: bytes, part: bytes / (total || 1) });

  const row = (p: Piece, top: number) => {
    const safe = p.loose ? [] : ways.safe(p.path);
    return entry({
      pic: picture(p.path, p.dir), name: p.loose ? t("slice.small", { name: base_name(p.path) }) : base_name(p.path), at: p.path, open: p.dir ? () => ways.map(p.path) : undefined,
      note: p.path.endsWith(".code_sign_clone") && t("what.sign_clone"), meta: p.mtime > 0 && ago(p.mtime), size: p.size, part: p.size / top,
      acts: [safe.length > 0 && h("button", { onclick: () => ways.clean(safe) }, t("slice.clean", { size: size(ways.sum(safe)) })),
        p.dir ? act("map", t("slice.map"), () => ways.map(p.path)) : act("cloud", t("cloud.send"), () => offload(p.path, p.size)), !p.dir && look(p.path), reveal(p.path)],
    });
  };

  /** Снимок или видео: нажатие открывает быстрый просмотр. */
  const tile = (p: Piece) => {
    const img = picture(p.path, false) as HTMLImageElement;
    if (isMedia(p.path)) shoot(img, p.path, 320);
    return h("li", { class: "tile", "data-path": p.path },
      h("button", { class: "frame", title: t("ui.look"), "aria-label": `${t("ui.look")}: ${base_name(p.path)}`, onclick: () => peek(p.path) }, img),
      h("div", { class: "cap" }, h("b", { title: p.path }, h("bdi", null, base_name(p.path))),
        h("div", null, h("span", { class: "muted" }, size(p.size)), h("span", { class: "acts" }, act("cloud", t("cloud.send"), () => offload(p.path, p.size)), reveal(p.path)))));
  };

  const draw = async (key: string, st: State): Promise<void> => {
    const mine = ++turn;
    if (!key) return at.replaceChildren();
    if (key !== last) all = false;
    last = key;
    again = () => void draw(key, st);
    const outside = st.outside.find((o) => o[0] === key)?.[1] ?? 0;
    let total = outside, hint = "", sorted = false, body: (Node | false)[] = [];
    if (key === "system") {
      const [list] = await call<[[string, number][], number]>("volumes");
      const rest = outside - list.reduce((a, v) => a + v[1], 0);
      hint = t("map.system_hint");
      body = [listing([...list.map(([n, b]) => line(t("vol." + n), b, outside)), rest > 5e7 && line(t("vol.rest"), rest, outside)])];
    } else if (key === "hidden") {
      const list = await call<string[]>("denied");
      hint = t("home.unseen_hint");
      body = [h("div", { class: "denied" }, list.length > 0 && h("h3", null, t("map.denied_list")), list.map((p) => path(p)), !st.access && h("div", null, openAccess()))];
    } else if (key === "free") {
      const [, purge] = await call<[[string, number][], number]>("volumes");
      total = st.free;
      hint = t("free.purge_hint");
      body = [listing([line(t("free.now"), st.free, st.free), line(t("free.purge"), purge, st.free)])];
    } else {
      const d = await call<{ total: number; pieces: Piece[] }>("slice", { kinds: partKinds(key), files: key === "media" && shots });
      total = d.total;
      sorted = true;
      const tiles = key === "media" && shots;
      if (key === "media") hint = t(shots ? "slice.media_hint" : "slice.dirs_hint");
      const list = order.sort(all ? d.pieces : d.pieces.slice(0, SHOWN));
      const top = d.pieces[0]?.size || 1, rest = d.total - list.reduce((a, p) => a + p.size, 0), more = d.pieces.length - SHOWN;
      body = [key === "media" && seg(["files", "dirs"] as const, shots ? "files" : "dirs", (k) => t("search." + k), (k) => { shots = k === "files"; all = false; void draw(key, st); }),
        tiles ? h("ul", { class: "tiles" }, list.map(tile)) : listing([...list.map((p) => row(p, top)), rest > 5e7 && line(t("slice.rest"), rest, top)]),
        more > 0 && h("button", { class: "link", onclick: () => { all = !all; void draw(key, st); } }, all ? t("ui.less") : t("ui.more", { n: more }))];
    }
    if (mine !== turn) return;
    const box = group(`${partName(key)} · ${size(total)}`, hint || false, body, h("div", { class: "row" }, sorted && order.el, act("close", t("ui.close"), close)));
    box.classList.add("slice");
    box.setAttribute("aria-label", partName(key));
    at.replaceChildren(box);
  };
  return draw;
}
