/** Настройки. */
import { open } from "@tauri-apps/plugin-dialog";
import { group, seg } from "./kit";
import { attempt, call, date, h, LANGS, num, path, size, t } from "./lib";
import { forget } from "./copies";
import { ruleEditor } from "./lists";
import { show, header, main, now, type Age, type Auto, type Page, type Settings, type Shield } from "./shell";
import { ageSelect } from "./age";
import { FACE } from "./cleaning";
import { updateRow } from "./update";

const toggle = (on: boolean, change: (on: boolean) => unknown, label: string) =>
  h("input", { type: "checkbox", role: "switch", class: "switch", "aria-label": label, checked: on, onchange: (e: Event) => change((e.target as HTMLInputElement).checked) });
/** Строка настройки: слева что это и зачем, справа управление. */
const opt = (name: string, hint: string | Node | null, control: Node | null | false) =>
  h("div", { class: "opt" }, h("span", null, name, typeof hint === "string" ? h("p", { class: "muted" }, hint) : hint), control);

export function settingsPage(relabel: (lang: string) => Promise<unknown>, at = ""): Page {
  const body = h("div", { class: "scroll form" });
  main.append(header(t("nav.settings"), false), body);
  const refresh = async () => {
    const v = await call<Settings>("settings");
    const y = body.scrollTop;
    const save = async (key: string, value: string) => {
      const r = await attempt(() => call<Settings>("set_setting", { key, value }));
      if (r && key === "lang") await relabel(r.lang_now); else void refresh();
    };
    const check = (key: "login" | "tray_title" | "update" | "notify") => opt(t("set." + key), null, toggle(v[key], (on) => save(key, on ? "1" : "0"), t("set." + key)));
    const lang = h("select", { "aria-label": t("set.lang"), onchange: () => save("lang", lang.value) }, h("option", { value: "auto" }, t("set.lang_auto")), Object.entries(LANGS).map(([c, n]) => h("option", { value: c }, n)));
    lang.value = v.lang;
    const theme = seg(["auto", "light", "dark"], v.theme ?? "auto", (x) => t(x === "auto" ? "set.lang_auto" : "theme." + x), (x) => save("theme", x));
    const quiet = h("div", { class: "opt col" }, h("div", { class: "row" }, h("span", { class: "grow1" }, t("rule.quiet"), h("p", { class: "muted" }, t("rule.quiet_hint"))), h("button", { onclick: async () => {
      const p = await open({ directory: true, multiple: false, defaultPath: now.st.home });
      if (typeof p === "string") { await attempt(() => call("set_quiet", { path: p, days: 0 })); void refresh(); }
    } }, t("rule.quiet_add"))),
      v.quiet.length > 0 && h("ul", { class: "quiet" }, v.quiet.map((q) => h("li", { class: "row" }, h("span", { class: "grow1" }, path(q.path)), h("span", { class: "muted small" }, q.until ? t("rule.until", { date: date(q.until) }) : t("rule.forever")),
        h("button", { class: "link", onclick: async () => { await attempt(() => call("set_quiet", { path: q.path, days: null })); void refresh(); } }, t("rule.remove"))))));
    const low = h("select", { "aria-label": t("set.low"), onchange: () => save("low_gb", low.value) }, [...new Set([0, 5, 10, 20, 50, 100, v.low_gb])].sort((a, b) => a - b).map((n) => h("option", { value: n }, n ? size(n * 1e9) : t("set.lang_auto"))));
    low.value = String(v.low_gb);
    const guard = async (x: Partial<Shield>) => { await attempt(() => call("set_shield", { shield: { ...v.shield, ...x } })); forget(); void refresh(); };
    const mine = h("div", { class: "opt col" }, h("div", { class: "row" }, h("span", { class: "grow1" }, t("shield.mine"), h("p", { class: "muted" }, t("shield.mine_hint"))), h("button", { onclick: async () => {
      const p = await open({ directory: true, multiple: false, defaultPath: now.st.home });
      if (typeof p === "string") void guard({ own: [...v.shield.own, p] });
    } }, t("shield.add"))),
      v.shield.own.length > 0 && h("ul", { class: "quiet" }, v.shield.own.map((p) => h("li", { class: "row" }, h("span", { class: "grow1" }, path(p)), h("button", { class: "link", onclick: () => guard({ own: v.shield.own.filter((x) => x !== p) }) }, t("rule.remove"))))));
    body.replaceChildren(
      group(t("set.general"), false, [opt(t("set.lang"), null, lang), opt(t("set.theme"), null, theme), check("login"), check("tray_title")]),
      group(t("rule.button"), false, [check("notify"), v.notify && h("div", { class: "opt" }, ruleEditor(v.rule, (rule) => attempt(() => call("set_rule", { rule })))), v.notify && quiet, v.notify && opt(t("set.low"), null, low)]),
      group(t("shield.title"), t("shield.hint"), [v.shield_lost && h("div", { class: "opt" }, h("span", { class: "grow1" }, t("shield.lost")), h("button", { class: "primary", onclick: async () => { await attempt(() => call("set_shield", { shield: v.shield, anew: true })); forget(); void refresh(); } }, t("shield.anew"))), ...(["keys", "photos", "bases"] as const).map((k) => opt(t(`shield.${k}_name`), t(`shield.${k}_hint`), toggle(v.shield[k], (on) => guard({ [k]: on }), t(`shield.${k}_name`)))), mine]),
      group(t("nav.clean"), false, [ageEditor(v.age), autoEditor(v.auto)]),
      group(t("set.data"), false, [
        opt(t("access.title"), t(now.st.full_access ? "access.on" : "access.text"), !now.st.full_access && h("button", { class: "primary", onclick: () => show("access") }, t("access.open"))),
        googleEditor(),
        opt(t("set.rescan"), t("set.rescan_hint"), h("button", { disabled: now.st.scanning, onclick: () => call("rescan") }, t("set.rescan_do")))]),
      group(t("update.title"), false, [updateRow(), check("update")]));
    body.scrollTop = y;
    if (at === "shield") [...body.querySelectorAll("h2, h3")].find((e) => e.textContent === t("shield.title"))?.scrollIntoView({ block: "start" });
    at = "";
  };
  void refresh();
  return { refresh: () => {} };
}

/** Google Диск через API: файл ключа, вход в браузере, отключение. */
function googleEditor() {
  const text = h("p", { class: "muted" }), keys = h("div", { class: "row" });
  const draw = async (busy = false) => {
    if (busy) {
      text.textContent = t("google.in_browser");
      return keys.replaceChildren(h("button", { onclick: () => call("google_cancel") }, t("ui.cancel")));
    }
    const g = await attempt(() => call<{ key: boolean; account: string | null } | null>("google_link"));
    // Пустой ответ: Google Диск выключен в программе.
    if (!g) return;
    row.hidden = false;
    text.textContent = g.account !== null ? t("google.on", { account: g.account }) : t(g.key ? "google.ready" : "google.hint");
    const pick = h("button", { class: g.key ? "link" : "", onclick: async () => {
      const p = await open({ multiple: false, filters: [{ name: "JSON", extensions: ["json"] }] });
      if (typeof p === "string") { await attempt(() => call("google_key", { path: p })); void draw(); }
    } }, t("google.pick"));
    keys.replaceChildren(...(g.account !== null
      ? [h("button", { onclick: async () => { await attempt(() => call("google_forget")); void draw(); } }, t("google.off"))]
      : g.key ? [pick, h("button", { class: "primary", onclick: async () => { void draw(true); await attempt(() => call("google_connect")); void draw(); } }, t("google.connect"))] : [pick]));
  };
  const row = opt(t("google.title"), text, keys);
  row.hidden = true;
  void draw();
  return row;
}

/** Давность: общий срок и свои для отдельных видов. */
function ageEditor(rule: Age) {
  const save = () => attempt(() => call("set_age", { age: rule }));
  const kinds = Object.keys(FACE).filter((k) => k !== "trash");
  const own = Object.keys(rule.kinds).length > 0;
  const box = h("div", { class: "opt col" });
  const draw = () => box.replaceChildren(
    h("div", { class: "row" }, h("span", { class: "grow1" }, t("age.title"), h("p", { class: "muted" }, t("age.hint"))), ageSelect(rule.all, t("age.title"), (n) => { rule.all = n; draw(); void save(); })),
    h("details", { open: own || opened, ontoggle: (e: Event) => (opened = (e.target as HTMLDetailsElement).open) }, h("summary", null, t("age.kinds")),
      h("div", { class: "rule" }, kinds.map((k) => h("div", { class: "row" }, h("span", { class: "grow1" }, t("junk." + k)),
        ageSelect(rule.kinds[k] ?? -1, t("junk." + k), (n) => { if (n < 0) delete rule.kinds[k]; else rule.kinds[k] = n; draw(); void save(); }, true))))));
  let opened = false;
  draw();
  return box;
}

/** Автоочистка выключена, пока человек сам её не включит, и сразу видно, что она заберёт. */
function autoEditor(a: Auto) {
  const next = h("p", { class: "muted small" });
  const save = async () => {
    await attempt(() => call("set_auto", { rule: a }));
    detail.hidden = !a.on;
    if (!a.on) return;
    const [n, bytes] = await call<[number, number]>("auto_preview", { rule: a });
    next.textContent = t("auto.now", { n: num(n), size: size(bytes) });
  };
  const pick = (values: number[], value: number, label: (n: number) => string, set: (n: number) => void) => {
    const e = h("select", { onchange: () => { set(+e.value); void save(); } }, [...new Set([...values, value])].sort((x, y) => x - y).map((n) => h("option", { value: n }, n ? label(n) : t("auto.any"))));
    e.value = String(value);
    return e;
  };
  const detail = h("div", { class: "rule", hidden: !a.on },
    h("label", { class: "row" }, h("span", { class: "grow1" }, t("auto.days")), pick([0, 14, 30, 60, 90], a.days, (n) => t("auto.n_days", { n: num(n) }), (n) => (a.days = n))),
    h("label", { class: "row" }, h("span", { class: "grow1" }, t("auto.free")), pick([0, 10, 20, 30, 50, 100], a.free_gb, (n) => size(n * 1e9), (n) => (a.free_gb = n))), next);
  if (a.on) void save();
  return h("div", { class: "opt col" }, h("div", { class: "row" }, h("span", { class: "grow1" }, t("auto.title"), h("p", { class: "muted" }, t("auto.hint"))), toggle(a.on, (on) => { a.on = on; void save(); }, t("auto.title"))), detail);
}
