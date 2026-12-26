/** Что стоит за одним цветом полоски на обзоре: от крупного к мелкому. */
import { offload } from "./cloud";
import { partKinds, partName, type Outside } from "./charts";
import { ago, attempt, base_name, call, h, path, size, t } from "./lib";

type Piece = { path: string; size: number; mtime: number; dir: boolean; loose: boolean };
export type Ways<I> = { map: (p: string) => void; safe: (p: string) => I[]; sum: (v: I[]) => number; clean: (v: I[]) => unknown };
type State = { outside: Outside; free: number; access: boolean };

const SHOWN = 12;

export function slicePanel<I>(at: HTMLElement, ways: Ways<I>, close: () => void) {
  let turn = 0;
  let all = false;
  let last = "";
  const reveal = (p: string) => h("button", { onclick: () => attempt(() => call("reveal", { path: p })) }, t("ui.reveal"));
  const line = (name: string, bytes: number) => h("li", { class: "find" }, h("div", null, h("b", null, name)), h("b", { class: "n" }, size(bytes)), h("span"));

  const row = (p: Piece) => {
    const safe = p.loose ? [] : ways.safe(p.path);
    const name = p.loose ? t("slice.small", { name: base_name(p.path) }) : base_name(p.path);
    return h("li", { class: "find" },
      h("div", null, h("b", null, h("bdi", null, name)), " ", path(p.path), p.path.endsWith(".code_sign_clone") && h("span", { class: "muted" }, t("what.sign_clone"))),
      h("b", { class: "n", title: p.mtime ? ago(p.mtime) : undefined }, size(p.size)),
      h("div", { class: "row end" },
        safe.length > 0 && h("button", { onclick: () => ways.clean(safe) }, t("slice.clean", { size: size(ways.sum(safe)) })),
        p.dir ? h("button", { onclick: () => ways.map(p.path) }, t("slice.map")) : h("button", { onclick: () => offload(p.path, p.size) }, t("cloud.send")),
        reveal(p.path)));
  };

  const draw = async (key: string, st: State): Promise<void> => {
    const mine = ++turn;
    if (!key) return at.replaceChildren();
    if (key !== last) all = false;
    last = key;
    const outside = st.outside.find((o) => o[0] === key)?.[1] ?? 0;
    let total = outside, body: (Node | false)[] = [];
    if (key === "system") {
      const [list] = await call<[[string, number][], number]>("volumes");
      const rest = outside - list.reduce((a, v) => a + v[1], 0);
      body = [h("p", { class: "muted" }, t("map.system_hint")), h("ul", { class: "rows" }, list.map(([n, b]) => line(t("vol." + n), b)), rest > 5e7 && line(t("vol.rest"), rest))];
    } else if (key === "hidden") {
      const list = await call<string[]>("denied");
      body = [h("p", { class: "muted" }, t("home.unseen_hint")),
        !st.access && h("button", { class: "primary", onclick: () => call("open_access_settings") }, t("access.open")),
        list.length > 0 && h("h3", null, t("map.denied_list")), h("ul", { class: "denied" }, list.map((p) => h("li", null, path(p))))];
    } else if (key === "free") {
      const [, purge] = await call<[[string, number][], number]>("volumes");
      total = st.free;
      body = [h("ul", { class: "rows" }, line(t("free.now"), st.free), line(t("free.purge"), purge)), h("p", { class: "muted small" }, t("free.purge_hint"))];
    } else {
      const d = await call<{ total: number; pieces: Piece[] }>("slice", { kinds: partKinds(key) });
      total = d.total;
      const list = all ? d.pieces : d.pieces.slice(0, SHOWN);
      const rest = d.total - list.reduce((a, p) => a + p.size, 0);
      const more = d.pieces.length - SHOWN;
      body = [h("ul", { class: "rows" }, list.map(row), rest > 5e7 && line(t("slice.rest"), rest)),
        more > 0 && h("button", { class: "link", onclick: () => { all = !all; void draw(key, st); } }, all ? t("ui.less") : t("ui.more", { n: more }))];
    }
    if (mine !== turn) return;
    at.replaceChildren(h("div", { class: "slice", role: "region", "aria-label": partName(key) },
      h("div", { class: "row head" }, h("h2", null, partName(key), " ", h("span", { class: "muted" }, size(total))),
        h("button", { class: "link", onclick: close }, t("ui.close"))), ...body.filter((x) => x !== false)));
  };
  return draw;
}
