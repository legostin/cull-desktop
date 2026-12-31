/** Каркас окна: где рисуется страница, её заголовок, переходы и общее состояние диска. */
import { act, glyph, type Glyph } from "./kit";
import { h, t, type Msg } from "./lib";
import type { Outside, Point } from "./charts";
import { goTo } from "./map";

export type Status = { disk: { total: number; free: number; used: number }; files: number; outside: Outside; scanned_at: number; scanning: boolean; ready: boolean; full_access: boolean; home: string; reclaim: number; trash: number | null; low: boolean; forecast: { state: "early"; days: number } | { state: "steady" } | { state: "full"; days: number; per_day: number } };
export type Growth = { path: string; before: number; now: number; repo: boolean; causes: { name: string; size: number; kind: string | null }[] };
export type Rule = { gb: number; percent: number; both: boolean; hours: number };
export type FolderRule = ({ mode: "own" } & Rule) | { mode: "off" };
export type Folder = { path: string; size: number | null; day_ago: number | null; rule: FolderRule | null; points: Point[] };
export type Auto = { on: boolean; days: number; free_gb: number };
/** Сколько дней без изменений должно пройти: общий срок и свои для отдельных видов. */
export type Age = { all: number; kinds: Record<string, number> };
export type Shield = { keys: boolean; photos: boolean; bases: boolean; own: string[] };
export type Settings = { lang: string; lang_now: string; theme: string; notify: boolean; tray_title: boolean; rule: Rule; quiet: { path: string; until: number }[]; shield: Shield; shield_lost: boolean; low_gb: number; auto: Auto; age: Age; update: boolean; login: boolean };
export type Outcome = { path: string; size: number; error: Msg | null; soft: Msg[] };
export type Page = { refresh: () => unknown; close?: () => void };

export const main = h("main");
export const now = {} as { st: Status };

type Kid = Node | false | null | undefined;
/** Заголовок страницы: что здесь, зачем это и чем можно управлять. */
export const header = (title: string, hint: string | false, tools: Kid[] = [], back?: () => unknown) =>
  h("header", { class: "top", "data-tauri-drag-region": true },
    h("div", { class: "headline" }, back && act("back", t("ui.back"), back),
      h("div", null, h("h1", { "data-tauri-drag-region": true }, title), hint && h("p", { class: "muted" }, hint))),
    h("div", { class: "tools" }, tools));

let router: (n: string) => void = () => {};
export const setRouter = (f: typeof router) => (router = f);
export const show = (n: string) => router(n);
export const toMap = (p: string) => { goTo(p); show("map"); };
export const openAccess = () => h("button", { class: "primary", onclick: () => show("access") }, t("access.open"));
export const iconText = (g: Glyph, text: string) => [glyph(g), h("span", null, text)];
