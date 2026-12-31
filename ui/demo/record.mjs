// Записывает анимации для README и сайта: настоящий интерфейс, но вместо диска вымышленные папки из backend.js.
//   PLAYWRIGHT=/путь/к/playwright-core node ui/demo/record.mjs [папка для кадров] [сценарий ...]
// Нужны Google Chrome и ffmpeg. Результат: docs/*.gif и site/public/media/*.
import { execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";

const root = path.join(import.meta.dirname, "../..");
const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT || "playwright-core");
const [dir = fs.mkdtempSync(path.join(os.tmpdir(), "cull-demo-")), ...only] = process.argv.slice(2);
const FPS = 20, W = 1040, H = 700, PORT = 5191;

// Системные значки берём у macOS при записи, в репозитории их не держим.
const ICONS = JSON.parse(execFileSync("osascript", ["-l", "JavaScript", "-e", `
ObjC.import("AppKit");
const png = (t) => { const i = $.NSWorkspace.sharedWorkspace.iconForFileType(t); const n = $.NSImage.alloc.initWithSize($.NSMakeSize(56, 56));
  n.lockFocus; i.drawInRect($.NSMakeRect(0, 0, 56, 56)); n.unlockFocus;
  const r = $.NSBitmapImageRep.imageRepWithData(n.TIFFRepresentation);
  return "data:image/png;base64," + ObjC.unwrap(r.representationUsingTypeProperties(4, $({})).base64EncodedStringWithOptions(0)); };
JSON.stringify({ folder: png("public.folder"), app: png("com.apple.application-bundle"), "": png("public.data"), ".mov": png("mov"), ".dmg": png("dmg"), ".zip": png("zip") })`], { maxBuffer: 1e8 }).toString());

/** Рука: двигает мышь по кадрам, чтобы движение было ровным при любой скорости съёмки. */
class Hand {
  constructor(page, out) { Object.assign(this, { page, out, n: 0, x: W * 0.62, y: H * 0.72, app: page.frame({ url: /demo\/app/ }) }); }
  async shot(down) {
    await this.page.evaluate(([x, y, d]) => window.place(x, y, d), [this.x, this.y, down]);
    await this.page.screenshot({ path: path.join(this.out, String(this.n++).padStart(4, "0") + ".jpg"), type: "jpeg", quality: 96 });
  }
  async hold(sec) { for (let i = 0; i < sec * FPS; i++) await this.shot(); }
  async go(x, y, sec) {
    const [x0, y0] = [this.x, this.y], far = Math.hypot(x - x0, y - y0), n = Math.max(6, Math.round((sec ?? 0.35 + far / 1100) * FPS));
    for (let i = 1; i <= n; i++) {
      const t = i / n, e = t < 0.5 ? 4 * t ** 3 : 1 - (-2 * t + 2) ** 3 / 2;
      [this.x, this.y] = [x0 + (x - x0) * e, y0 + (y - y0) * e];
      await this.page.mouse.move(this.x, this.y);
      await this.shot();
    }
  }
  async to(css, dx = 0.5) {
    const b = await this.app.locator(css).first().boundingBox();
    if (!b) throw new Error("не видно: " + css);
    await this.go(b.x + b.width * dx, b.y + b.height / 2);
  }
  async press(twice) {
    await this.shot(true);
    await this.page.mouse.click(this.x, this.y, { clickCount: twice ? 2 : 1 });
    await this.shot(true);
    await this.hold(0.3);
  }
  async click(css, dx) { await this.to(css, dx); await this.hold(0.15); await this.press(); }
  /** Блок карты по пути от открытой папки. */
  async block(at, name) {
    const c = await this.app.locator("canvas").boundingBox();
    const r = await this.app.evaluate(async ([at, name, w, h]) => {
      const { rects } = await window.__TAURI_INTERNALS__.invoke("treemap", { path: at, w, h });
      const full = (i) => (i < 0 ? "" : full(rects[i].up) + "/" + rects[i].name);
      return rects.find((_, i) => full(i) === "/" + name);
    }, [at, name, c.width, c.height]);
    await this.go(c.x + r.x + Math.min(r.w / 2, 90), c.y + r.y + 9);
  }
}
const nav = (n) => `.nav button:nth-child(${n})`;
const HOME = "/Users/demo";
const SCENES = {
  /** Обзор, карта, папка внутри папки. */
  map: ["home", async (h) => {
    await h.hold(0.9);
    await h.to(".hero .bar button:nth-child(1)"); await h.hold(0.5); await h.to(".hero .bar button:nth-child(2)"); await h.hold(0.5);
    await h.click(nav(3)); await h.hold(0.4);
    await h.block(HOME, "projects/render-engine/target"); await h.hold(0.4); await h.press(); await h.hold(1.3);
    await h.block(HOME, "Library/Developer"); await h.hold(0.2); await h.press(true); await h.hold(1.4);
    await h.click(".crumbs .icon"); await h.hold(1);
  }],
  /** Находки: что это, почему можно удалить, и уборка в Корзину. */
  clean: ["clean", async (h) => {
    await h.hold(0.8);
    await h.click('[data-kind="artifact"] .kindhead button', 0.35); await h.hold(0.5);
    await h.click('[data-kind="artifact"] .entry .acts button'); await h.hold(1.6);
    await h.click(".action .primary"); await h.hold(1.4);
    await h.click("dialog .primary"); await h.hold(2.2);
  }],
  /** Что выросло: за день и за неделю. */
  growth: ["changes", async (h) => {
    await h.hold(1);
    const c = await h.app.locator(".chart").boundingBox();
    await h.go(c.x + c.width * 0.3, c.y + 90); await h.go(c.x + c.width * 0.93, c.y + 90, 1.7); await h.hold(0.5);
    await h.to(".entry .causes", 0.2); await h.hold(1.1);
    await h.click(".tools .seg button:nth-child(2)", 0.5); await h.hold(1.6);
  }],
  /** Самые большие фото и видео картинками. */
  media: ["home", async (h) => {
    await h.hold(0.8);
    await h.click('.hero .bar [data-part$="media"]'); await h.hold(0.5);
    await h.app.locator(".slice").evaluate((e) => e.scrollIntoView({ behavior: "smooth" })); await h.hold(1.2);
    await h.to(".tile:nth-child(2) .frame"); await h.hold(0.6); await h.to(".tile:nth-child(8) .frame"); await h.hold(0.4);
    await h.to('.tile:nth-child(8) .acts button'); await h.hold(0.9);
    await h.click(".slice .seg button:nth-child(2)"); await h.hold(1.3);
    await h.click(".slice .seg button:nth-child(1)"); await h.hold(1.2);
  }],
  /** Законченные worktrees одной кнопкой. */
  trees: ["clean/worktree", async (h) => {
    await h.hold(1);
    await h.to('[data-kind="worktree"] .tag.review', 0.5); await h.hold(0.6);
    await h.click('[data-kind="worktree"] .entry:nth-child(2) .acts button'); await h.hold(1.2);
    await h.click('[data-kind="worktree"] .notice .primary'); await h.hold(1.4);
    await h.click("dialog .primary"); await h.hold(2);
  }],
};

const vite = spawn(path.join(root, "node_modules/.bin/vite"), ["ui", "--port", String(PORT), "--host", "127.0.0.1"], { cwd: root, stdio: "ignore" });
const base = `http://127.0.0.1:${PORT}/demo/index.html`;
for (let i = 0; i < 100 && !(await fetch(base).catch(() => 0)); i++) await new Promise((r) => setTimeout(r, 100));
const browser = await chromium.launch({ channel: "chrome" });
const ff = (...a) => execFileSync("ffmpeg", ["-y", "-v", "error", ...a]);
const media = path.join(root, "site/public/media"), docs = path.join(root, "docs");
[media, docs].forEach((d) => fs.mkdirSync(d, { recursive: true }));
try {
  for (const [name, [hash, play]] of Object.entries(SCENES)) for (const lang of ["ru", "en"]) {
    if (only.length && !only.includes(name) && !only.includes(`${name}-${lang}`)) continue;
    const id = `${name}-${lang}`, out = path.join(dir, id);
    fs.rmSync(out, { recursive: true, force: true });
    fs.mkdirSync(out, { recursive: true });
    const page = await browser.newPage({ viewport: { width: W, height: H }, deviceScaleFactor: 2, colorScheme: "light" });
    page.on("pageerror", (e) => console.error(id, e.message));
    await page.addInitScript((i) => (window.ICONS = i), ICONS);
    await page.goto(`${base}?lang=${lang}#${hash}`);
    await page.frameLocator("#app").locator("main .sheet:not(.ghost), main canvas").first().waitFor();
    await page.waitForTimeout(700);
    const hand = new Hand(page, out);
    await play(hand);
    await page.close();
    const src = ["-framerate", String(FPS), "-i", path.join(out, "%04d.jpg")];
    ff(...src, "-vf", "scale=1560:-2:flags=lanczos,format=yuv420p", "-c:v", "libx264", "-preset", "veryslow", "-crf", "25", "-tune", "animation", "-movflags", "+faststart", path.join(media, id + ".mp4"));
    ff("-i", path.join(out, "0000.jpg"), "-vf", "scale=1560:-2:flags=lanczos", "-q:v", "4", path.join(media, id + ".jpg"));
    ff(...src, "-vf", "fps=12.5,scale=1040:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=160:stats_mode=full[p];[b][p]paletteuse=dither=none:diff_mode=rectangle", path.join(docs, id + ".gif"));
    console.log(id, `${(hand.n / FPS).toFixed(1)} с`, ...[path.join(media, id + ".mp4"), path.join(docs, id + ".gif")].filter(fs.existsSync).map((f) => Math.round(fs.statSync(f).size / 1024) + " КБ"));
  }
} finally {
  await browser.close();
  vite.kill();
}
