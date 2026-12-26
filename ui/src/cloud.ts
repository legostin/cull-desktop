import { listen } from "@tauri-apps/api/event";
import { attempt, base_name, call, confirm, h, num, path, say, size, t, toast, type Msg } from "./lib";

type Place = { id: string; name: string; account: string | null; free: number | null; trouble: string | null };
type Progress = { stage: "copy" | "send"; sent: number; total: number; files: number; files_done: number; note: string | null; offline: boolean };
type Moved = { to: string; size: number; released: boolean };

/** Спрашивает, куда выгрузить, и показывает ход отправки поверх любого раздела. */
export async function offload(p: string, bytes: number) {
  const places = await attempt(() => call<Place[]>("cloud_places"));
  if (!places) return;
  if (!places.length) return void toast(t("cloud.none"));
  const fits = (x: Place) => !x.trouble && (x.free === null || x.free > bytes);
  let to = (places.find(fits) ?? places[0]).id;
  const name = base_name(p);
  const ok = await confirm(t("cloud.title", { name }), [
    h("p", null, path(p), " ", h("b", null, size(bytes))),
    h("div", { class: "places" }, places.map((x) => h("label", null,
      h("input", { type: "radio", name: "place", checked: x.id === to, disabled: !fits(x), onchange: () => (to = x.id) }),
      h("span", null, h("b", null, x.name), x.account && h("span", { class: "muted" }, " ", x.account),
        h("p", { class: "muted" }, x.trouble ? x.trouble : x.free === null ? t("cloud.free_unknown") : fits(x) ? t("cloud.free", { size: size(x.free) }) : t("cloud.no_room")))))),
    h("p", { class: "muted" }, t("cloud.steps")),
  ], t("cloud.send"));
  if (!ok) return;

  const note = h("p", { class: "muted" }, t("cloud.copying"));
  const bar = h("progress", { "aria-label": t("cloud.send") });
  const stop = h("button", { class: "link", onclick: () => { stop.disabled = true; void call("cloud_stop"); } }, t("ui.cancel"));
  const card = h("section", { class: "sending", role: "status" }, h("div", { class: "row" }, h("b", { class: "grow1" }, h("bdi", null, name)), stop), bar, note);
  const end = (text: string, bad = false) => {
    bar.remove();
    note.textContent = text;
    note.className = bad ? "bad" : "";
    stop.replaceWith(h("button", { class: "link", onclick: () => card.remove() }, t("ui.close")));
  };
  document.querySelector(".sending")?.remove();
  document.body.append(card);
  const off = await listen<Progress>("offload", ({ payload: g }) => {
    if (g.stage === "copy") return;
    // Пока облако молчит, честнее бегущая полоса, чем ноль.
    if (g.sent > 0) { bar.max = g.total; bar.value = g.sent; }
    note.textContent = t("cloud.sending", { done: size(g.sent), total: size(g.total) }) + (g.files > 1 ? ` · ${num(g.files_done)} / ${num(g.files)}` : "") + (g.note ? `. ${g.note}` : "") + (g.offline ? `. ${t("google.waiting_net")}` : "");
  });
  try {
    const m = await call<Moved>("cloud_send", { path: p, place: to });
    end(t(m.released ? "cloud.done" : "cloud.done_kept"));
  } catch (e) {
    end(say(e as Msg), true);
  }
  off();
}
