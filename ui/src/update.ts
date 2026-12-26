/** Новая версия: сообщение на главном экране и строка в настройках. */
import { listen } from "@tauri-apps/api/event";
import { badge } from "./kit";
import { attempt, call, h, size, t } from "./lib";

type Version = { now: string; new: string | null; notes: string | null };

/** Скачивание продолжается, даже если открыть другой раздел. */
let going = false;

function installer(v: Version, note: HTMLElement) {
  const b = h("button", { class: "primary", disabled: going, onclick: async () => {
    going = b.disabled = true;
    const off = await listen<[number, number | null]>("update", ({ payload: [got, all] }) => (note.textContent = t("update.loading", { done: size(got), total: all ? size(all) : "…" })));
    // При успехе приложение перезапустится, сюда возвращаемся только с ошибкой.
    await attempt(() => call("update_install"));
    off();
    going = b.disabled = false;
    note.textContent = v.notes ?? "";
  } }, t("update.install"));
  return b;
}

export function updateNotice() {
  const box = h("div");
  void call<Version>("version").then((v) => {
    if (!v?.new) return;
    const note = h("span", { class: "muted" }, v.notes ?? "");
    box.className = "notice";
    box.append(badge("down", "var(--accent)"), h("p", null, h("b", null, t("update.found", { version: v.new })), note), installer(v, note));
  });
  return box;
}

export function updateRow() {
  const note = h("p", { class: "muted" }), keys = h("div", { class: "row" });
  const draw = (v: Version | undefined, checked = false) => {
    if (!v) return;
    note.textContent = v.new ? t("update.found", { version: v.new }) : checked ? `${v.now} · ${t("update.latest")}` : v.now;
    const look = h("button", { disabled: going, onclick: async () => {
      look.disabled = true;
      const r = await attempt(() => call<Version>("update_check"));
      look.disabled = false;
      draw(r ?? v, !!r);
    } }, t("update.check"));
    keys.replaceChildren(v.new ? installer(v, note) : look);
  };
  void call<Version>("version").then((v) => draw(v));
  return h("div", { class: "opt" }, h("span", null, "Space Safer", note), keys);
}
