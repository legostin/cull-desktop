import { listen } from "@tauri-apps/api/event";
import { attempt, base_name, call, confirm, h, num, path, say, size, t, toast, type Msg } from "./lib";

type Place = { id: string; name: string; account: string | null; free: number | null; trouble: string | null };
type Progress = { stage: "copy" | "pack" | "check" | "send" | "fetch" | "unpack"; sent: number; total: number; files: number; files_done: number; note: string | null; offline: boolean };
type Plan = { pack: boolean; folder: boolean; files: number; links: number; notes: string[] };
type Moved = { to: string; size: number; released: boolean };

/** Спрашивает, куда выгрузить, и показывает ход отправки поверх любого раздела. */
export async function offload(p: string, bytes: number) {
  const found = await attempt(() => Promise.all([call<Place[]>("cloud_places"), call<Plan>("cloud_check", { path: p })]));
  if (!found) return;
  const [places, plan] = found;
  if (!places.length) return void toast(t("cloud.none"));
  const fits = (x: Place) => !x.trouble && (x.free === null || x.free > bytes);
  let to = (places.find(fits) ?? places[0]).id;
  let folder = false;
  // С такого числа файлов поштучная отправка тянется часами.
  const SLOW = 5000;
  const way = (dir: boolean, title: string, ...notes: (string | false)[]) => h("label", null,
    h("input", { type: "radio", name: "way", checked: dir === folder, onchange: () => (folder = dir) }),
    h("span", null, h("b", null, t(title)), notes.map((n) => n && h("p", { class: "muted" }, n))));
  const name = base_name(p);
  const ok = await confirm(t("cloud.title", { name }), [
    h("p", null, path(p), " ", h("b", null, size(bytes))),
    plan.notes.map((n) => h("p", { class: "warn" }, t(n))),
    h("div", { class: "places" }, places.map((x) => h("label", null,
      h("input", { type: "radio", name: "place", checked: x.id === to, disabled: !fits(x), onchange: () => (to = x.id) }),
      h("span", null, h("b", null, x.name), x.account && h("span", { class: "muted" }, " ", x.account),
        h("p", { class: "muted" }, x.trouble ? x.trouble : x.free === null ? t("cloud.free_unknown") : fits(x) ? t("cloud.free", { size: size(x.free) }) : t("cloud.no_room")))))),
    !plan.pack ? null : !plan.folder ? h("p", null, t("cloud.pack_note")) : h("div", { class: "places ways" },
      way(false, "cloud.as_pack", t("cloud.pack_note")),
      way(true, "cloud.as_folder", t("cloud.folder_note"), plan.links > 0 && t("cloud.folder_links", { n: num(plan.links) }), plan.files > SLOW && t("cloud.folder_files", { n: num(plan.files) }))),
    h("p", { class: "muted" }, t("cloud.steps")),
  ], t("cloud.send"));
  if (!ok) return;
  await track(name, t("cloud.send"), async () => {
    const m = await call<Moved>("cloud_send", { path: p, place: to, folder, sure: plan.notes });
    return t(m.released ? "cloud.done" : "cloud.done_kept");
  });
}

/** Возвращает папку из архива в облаке. */
export const bringBack = (p: string, id: number) => track(base_name(p), t("journal.restore"), async () => {
  await call("cloud_back", { id });
  return t("cloud.back_done");
}, "cloud.back_cancelled");

const STAGE: Partial<Record<Progress["stage"], string>> = { pack: "cloud.packing", check: "cloud.checking", fetch: "cloud.fetching" };

/** Карточка с ходом работы и отменой, видна поверх любого раздела. */
async function track(name: string, label: string, work: () => Promise<string>, cancelled = "cloud.cancelled") {
  const note = h("p", { class: "muted" }, t("cloud.copying"));
  const bar = h("progress", { "aria-label": label });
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
  let stage = "";
  const off = await listen<Progress>("offload", ({ payload: g }) => {
    if (g.stage === "copy") return;
    if (g.stage !== stage) { stage = g.stage; bar.removeAttribute("value"); }
    if (g.stage === "unpack") return void (note.textContent = t("cloud.unpacking"));
    // Пока облако молчит, честнее бегущая полоса, чем ноль.
    if (g.sent > 0) { bar.max = g.total; bar.value = g.sent; }
    note.textContent = t(STAGE[g.stage] ?? "cloud.sending", { done: size(g.sent), total: size(g.total) }) + (g.files > 1 ? ` · ${num(g.files_done)} / ${num(g.files)}` : "") + (g.note ? `. ${g.note}` : "") + (g.offline ? `. ${t("google.waiting_net")}` : "");
  });
  try {
    end(await work());
  } catch (e) {
    end((e as Msg).code === "cloud.cancelled" ? t(cancelled) : say(e as Msg), true);
  }
  off();
}
