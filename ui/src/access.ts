/** Доступ к закрытым папкам: зачем он, что работает без него, и два пути получить его. */
import { listen } from "@tauri-apps/api/event";
import { act, badge, glyph, group, guard, picture, waiting } from "./kit";
import { attempt, call, h, t, toast } from "./lib";
import { header, main, now, show, type Page } from "./shell";

type Labels = { section: string; folders: string; add: string; bypass: string; ok: string; turn_on: string; quit: string };
type Access = { full: boolean; steps: boolean; folders: { key: string; name: string; path: string; open: boolean }[]; placed: boolean | null; replaces: boolean; labels: Labels };

/** Окно macOS поверх настроек. */
type Over = "nothing" | "picker" | "review" | "ask";

const COUNT = 6;
/** Шаги для macOS 27.3 и новее. Названия кнопок приходят из самой macOS. */
const steps = (l: Labels) => Array.from({ length: COUNT }, (_, i) => ({ text: t(`guide.${i + 1}`, l), note: t(`guide.${i + 1}n`, l) }));
const lines = (key: string) => h("ul", { class: "ticks" }, t(key).split("\n").map((x) => h("li", null, x)));

export function accessPage(): Page {
  const body = h("div", { class: "scroll form" }, waiting());
  main.append(header(t("access.page"), t("access.lead"), [], () => show("settings")), body);
  let refused = "";
  const draw = () => guard(body, async () => {
    const a = await call<Access>("access");
    const why = h("div", { class: "sheet pad why" },
      h("div", null, h("h2", null, t("access.now")), lines("access.now_list")),
      h("div", { class: a.full ? "" : "later" }, h("h2", null, t(a.full ? "access.on" : "access.more")), lines("access.more_list")),
      h("p", { class: "muted" }, glyph("lock"), h("span", null, t("access.private"))));
    if (a.full) return body.replaceChildren(why);
    const folder = (f: Access["folders"][number]) => {
      const ask = h("button", { onclick: async () => {
        ask.disabled = true;
        const ok = await attempt(() => call<boolean>("allow_folder", { key: f.key }));
        refused = ok === false ? f.key : "";
        if (ok) toast(t("access.opened", { name: f.name }));
        await draw();
      } }, t("access.allow"));
      return h("div", { class: "opt" }, picture(f.path), h("span", null, h("bdi", null, f.name),
        refused === f.key && h("p", { class: "bad" }, t("access.refused", a.labels))),
        f.open ? h("em", { class: "done" }, t("access.allowed")) : refused === f.key ? h("button", { onclick: () => call("folders_settings") }, t("access.section")) : ask);
    };
    const place = a.placed === false;
    const go = h("button", { class: "primary", onclick: async () => {
      go.disabled = true;
      // После переноса программа откроется уже из «Программ» на этой же странице.
      await attempt(() => call(place ? "install_app" : "open_access_settings"));
      go.disabled = false;
    } }, t(place ? "access.move_do" : "access.begin"));
    body.replaceChildren(why,
      group(t("access.some"), t("access.some_hint"), a.folders.map(folder)),
      group(t("access.full"), t("access.full_hint"), [
        place && h("div", { class: "opt" }, badge("apps", "var(--c1)"), h("span", null, t("access.move"), h("p", { class: "muted" }, t("access.move_hint"), a.replaces && " " + t("access.move_over"))), go),
        a.steps ? h("ol", { class: "steps" + (place ? " later" : "") }, steps(a.labels).map((x) => h("li", null, h("b", null, x.text), h("p", { class: "muted" }, x.note))))
          : h("div", { class: "opt" }, h("span", null, t("helper.title"), h("p", { class: "muted" }, t("helper.text")))),
        !place && h("div", { class: "opt" }, h("span", { class: "muted" }, t("access.along")), go)]));
  });
  void draw();
  // Доступ мог измениться в Системных настройках, пока окно было не впереди.
  let had = now.st.full_access;
  return { refresh: () => { if (had !== now.st.full_access) { had = now.st.full_access; void draw(); } } };
}

/** Маленькое окно рядом с Системными настройками: один шаг за раз. */
export async function guideWindow(app: HTMLElement, icon: string) {
  document.body.classList.add("helper");
  document.body.dataset.tauriDragRegion = "";
  const { labels } = await call<Access>("access");
  const guided = location.hash === "#helper-steps";
  const img = h("img", { src: icon, alt: "Space Safer", draggable: !guided });
  // Браузерное перетаскивание отменяем: вместо него система начинает тащить само приложение.
  img.addEventListener("dragstart", (e) => { e.preventDefault(); if (!guided) void call("drag_app"); });
  const text = h("div", { class: "say", "aria-live": "polite" });
  app.replaceChildren(img, text, h("div", { class: "x" }, act("close", t("ui.cancel"), () => call("close_helper"))));
  const list = steps(labels);
  let at = 0, over = false, open: Over = "nothing";
  const draw = () => {
    if (over) return;
    if (!guided) return text.replaceChildren(h("h2", null, t("helper.title")), h("p", { class: "muted" }, t("helper.text")));
    text.replaceChildren(
      h("p", { class: "muted small" }, t("guide.step", { n: at + 1, total: COUNT })),
      h("h2", null, list[at].text), h("p", { class: "muted" }, list[at].note),
      h("div", { class: "row" }, h("button", { disabled: !at, onclick: () => { at--; draw(); } }, t("ui.back")),
        at < COUNT - 1 && h("button", { class: "primary", onclick: () => { at++; draw(); } }, t("guide.next"))));
  };
  draw();
  // Шаг меняем, только когда открылось или закрылось окно macOS: кнопками тоже можно листать.
  await listen<Over>("dialog", (e) => {
    if (e.payload === open) return;
    open = e.payload;
    if (open === "picker") at = 1;
    else if (open === "review") at = 3;
    // Короткий вопрос до предупреждений предлагает выбрать способ, а после них перезапуск.
    else if (open === "ask") at = at < 3 ? 2 : 5;
    else if (at === 1) at = 2;
    draw();
  });
  await listen<boolean>("granted", (e) => {
    over = true;
    img.draggable = false;
    text.replaceChildren(h("h2", null, t("helper.done")), h("p", { class: "muted" }, t(e.payload ? "access.on" : "guide.restart_text", labels)),
      ...(e.payload ? [] : [h("div", { class: "row" }, h("button", { class: "primary", onclick: () => attempt(() => call("restart_app")) }, t("guide.restart")))]));
  });
}
