/** Выбор давности: неделя, два месяца, год или свой срок в днях. */
import { confirm, h, num, t } from "./lib";

const USUAL: Record<number, string> = { 0: "age.any", 7: "age.week", 60: "age.months", 365: "age.year" };
const name = (n: number) => (n < 0 ? t("age.general") : USUAL[n] ? t(USUAL[n]) : t("age.days", { n: num(n) }));

/** `general`: строка вида, которая может следовать общему сроку (−1). */
export function ageSelect(value: number, label: string, set: (n: number) => unknown, general = false) {
  const days = [...new Set([...(general ? [-1] : []), 0, 7, 60, 365, value])].sort((a, b) => a - b);
  const e = h("select", { "aria-label": label, title: label, onchange: async () => {
    if (e.value !== "own") return set(+e.value);
    const field = h("input", { type: "number", min: 1, max: 3650, step: 1, value: value > 0 ? value : 30, "aria-label": t("age.ask") });
    const ok = await confirm(t("age.ask"), field, t("age.set"));
    const n = Math.min(3650, Math.max(1, Math.round(Number(field.value) || 0)));
    if (ok && Number(field.value) > 0) set(n); else e.value = String(value);
  } }, days.map((n) => h("option", { value: n }, name(n))), h("option", { value: "own" }, t("age.own")));
  e.value = String(value);
  return e;
}
