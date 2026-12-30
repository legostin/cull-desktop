import { listen } from "@tauri-apps/api/event";
import { unlock } from "./copies";
import { glyph } from "./kit";
import { attempt, base_name, call, confirm, h, num, path, say, short, size, span, t, toast, type Msg } from "./lib";

type Place = { id: string; name: string; account: string | null; free: number | null; trouble: string | null };
type Progress = { stage: "wake" | "queue" | "copy" | "pack" | "check" | "send" | "fetch" | "unpack"; sent: number; total: number; files: number; files_done: number; note: string | null; offline: boolean };
type Plan = { pack: boolean; folder: boolean; files: number; links: number; notes: string[] };

/** Спрашивает, куда выгрузить, и показывает ход отправки поверх любого раздела. */
export async function offload(p: string, bytes: number): Promise<void> {
  let found: [Place[], Plan];
  try {
    found = await Promise.all([call<Place[]>("cloud_places"), call<Plan>("cloud_check", { path: p })]);
  } catch (e) {
    // Мешает защита: снять её можно здесь же, без похода в настройки.
    const m = e as Msg;
    if (!m.code?.startsWith("shield.")) return void toast(say(e), true);
    if ((await confirm(t("shield.stops"), h("p", null, say(m)), t(m.code === "shield.own" ? "shield.off" : "shield.open"))) && (await unlock(p, m))) await offload(p, bytes);
    return;
  }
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
  open = true;
  await begin(() => call("cloud_send", { path: p, place: to, folder, sure: plan.notes }));
}

/** Возвращает папку из архива в облаке. */
export const bringBack = (id: number) => { open = true; return begin(() => call("cloud_back", { id })); };

/** Итог приходит событием. Здесь ловим только отказ начать. */
async function begin(f: () => Promise<unknown>) {
  await attempt(f);
}

type Job = Progress & { id: number; path: string; back: boolean; end: { error: Msg | null; released: boolean } | null };
/** Что видно только со временем: скорость и когда данные сдвинулись в последний раз. */
type Pace = { stage: string; from: [number, number][]; moved: number };
const jobs = new Map<number, Job>(), pace = new Map<number, Pace>();
const cards = new Map<number, ReturnType<typeof card>>();
let open = true;
export const jobsBox = h("section", { class: "sending" });
/** Строка в боковой панели: по ней видно, что работа идёт, и ею же открывается список. */
export const jobsButton = h("button", { class: "bin jobs", hidden: true, onclick: () => { open = !open; draw(); } });

/** Шаги, которые проходит работа. Копия и очередь относятся к первому. */
const steps = (j: Job) => (j.back ? ["fetch", "check", "unpack"] : pack.has(j.id) ? ["pack", "check", "send"] : ["send"]);
const pack = new Set<number>();
const STEP: Record<Progress["stage"], string> = { wake: "cloud.wake", queue: "cloud.queue", copy: "cloud.copying", pack: "cloud.do_pack", check: "cloud.do_check", send: "cloud.do_send", fetch: "cloud.do_fetch", unpack: "cloud.unpacking" };
/** Столько секунд без движения терпим молча. */
const QUIET = 10;

function card(j: Job) {
  const what = h("p"), bar = h("progress", { "aria-label": base_name(j.path), max: 1 }), note = h("p", { class: "muted small" });
  const stop = h("button", { class: "link", onclick: () => { stop.disabled = true; void call("cloud_stop", { id: j.id }); } }, t("ui.cancel"));
  const close = h("button", { class: "link", onclick: () => { void call("cloud_dismiss", { id: j.id }); drop(j.id); } }, t("ui.close"));
  const el = h("div", { class: "job" }, h("div", { class: "row" }, h("b", { class: "grow1", title: short(j.path) }, h("bdi", null, base_name(j.path))), stop, close), what, bar, note);
  return { el, what, bar, note, stop, close };
}
const drop = (id: number) => { cards.get(id)?.el.remove(); [jobs, pace, cards].forEach((m) => m.delete(id)); pack.delete(id); draw(); };

function take(j: Job) {
  if (["queue", "pack", "check"].includes(j.stage)) pack.add(j.id);
  const at = Date.now() / 1000, old = pace.get(j.id);
  if (!old || old.stage !== j.stage) pace.set(j.id, { stage: j.stage, from: [[at, j.sent]], moved: at });
  else if (j.sent !== jobs.get(j.id)!.sent) {
    old.moved = at;
    old.from.push([at, j.sent]);
    // Скорость считаем за последние полминуты: iCloud сообщает о ходе рывками.
    while (old.from.length > 2 && at - old.from[0][0] > 30) old.from.shift();
  }
  jobs.set(j.id, j);
}

/** Сколько отправлено, как быстро и сколько осталось. Если данные стоят, говорим об этом прямо. */
function details(j: Job): [string, boolean] {
  const p = pace.get(j.id)!, at = Date.now() / 1000, still = at - p.moved;
  const why = [j.note, j.offline && t("google.waiting_net")].filter(Boolean).join(". ");
  if (why) return [why, true];
  if (j.stage === "wake") return ["", false];
  if (j.stage === "queue") return [t("cloud.queue_note"), false];
  if (j.stage === "send" && !j.sent) return [t("cloud.silent", { size: size(j.total), time: span(still) }), false];
  const done = !j.total ? "" : t("cloud.of", { done: size(j.sent), total: size(j.total) }) + (j.files > 1 ? ` · ${num(j.files_done)} / ${num(j.files)}` : "");
  if (j.total && j.sent >= j.total) return [done + " · " + t(j.stage === "send" ? "cloud.confirming" : "cloud.finishing"), false];
  if (still > QUIET) return [[done, t("cloud.still", { time: span(still) })].filter(Boolean).join(" · "), true];
  const [t0, b0] = p.from[0], [t1, b1] = p.from[p.from.length - 1];
  const speed = t1 - t0 > 2 ? (b1 - b0) / (t1 - t0) : 0;
  return [[done, speed > 0 && t("cloud.speed", { size: size(speed) }), speed > 0 && t("cloud.left", { time: span((j.total - j.sent) / speed) })].filter(Boolean).join(" · "), false];
}

function draw() {
  const all = [...jobs.values()], on = all.filter((j) => !j.end);
  jobsButton.hidden = !all.length;
  const sent = on.length === 1 && on[0].total && on[0].sent ? num((on[0].sent / on[0].total) * 100) + "%" : on.length ? num(on.length) : "";
  jobsButton.setAttribute("aria-expanded", String(open));
  jobsButton.replaceChildren(glyph("cloud"), h("span", null, t(on.length ? "cloud.jobs" : "cloud.jobs_done")), h("b", { class: "n" }, sent));
  jobsBox.hidden = !open || !all.length;
  if (jobsBox.hidden) return;
  for (const j of all) {
    let c = cards.get(j.id);
    if (!c) { cards.set(j.id, (c = card(j))); jobsBox.append(c.el); }
    c.stop.hidden = c.bar.hidden = c.note.hidden = !!j.end;
    c.close.hidden = !j.end;
    if (j.end) {
      const e = j.end.error;
      c.what.textContent = !e ? t(j.back ? "cloud.back_done" : j.end.released ? "cloud.done" : "cloud.done_kept") : e.code === "cloud.cancelled" ? t(j.back ? "cloud.back_cancelled" : e.code) : say(e);
      c.what.className = e ? "bad" : "";
      continue;
    }
    const list = steps(j), i = Math.max(0, list.indexOf(j.stage));
    const part = j.total && j.sent ? Math.min(1, j.sent / j.total) : 0;
    c.what.textContent = [list.length > 1 && t("cloud.step", { n: num(i + 1), all: num(list.length) }), t(STEP[j.stage]) + (part ? ` ${num(Math.floor(part * 100))}%` : "")].filter(Boolean).join(". ");
    // Пока облако молчит, честнее бегущая полоса, чем ноль. В очереди ничего не бежит.
    if (part || j.stage === "queue") c.bar.value = part;
    else c.bar.removeAttribute("value");
    const [text, bad] = details(j);
    c.note.textContent = text;
    c.note.classList.toggle("bad", bad);
  }
}

/** Показывает выгрузки, которые шли до открытия окна, и следит за всеми дальше. */
export async function watchJobs() {
  jobsBox.setAttribute("aria-label", t("cloud.jobs"));
  await listen<Job>("offload", ({ payload }) => { take(payload); draw(); });
  for (const j of await call<Job[]>("cloud_jobs")) if (!jobs.has(j.id)) take(j);
  draw();
  // Время без движения растёт и тогда, когда программа молчит.
  setInterval(() => { if ([...jobs.values()].some((j) => !j.end)) draw(); }, 1000);
}
