import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { en, ru } from "./texts.mjs";

const here = import.meta.dirname;
const out = path.join(here, "public");
const cfg = JSON.parse(fs.readFileSync(path.join(here, "config.json"), "utf8"));
// Имя берём у самой программы, в текстах вместо него стоит {app}.
const app = JSON.parse(fs.readFileSync(path.join(here, "../src-tauri/tauri.conf.json"), "utf8")).productName;
const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const repo = cfg.repo.replace(/\/$/, "");
const url = cfg.url && cfg.url.replace(/\/?$/, "/");
const file = cfg.download || (repo && repo + "/releases/latest");

function page(t) {
  const n = (v) => `${String(v).replace(".", t.dec)}\u00a0${t.gb}`;
  const own = url + (t.lang === "ru" ? "ru/" : "");
  const get = file
    ? `<a class="get" href="${esc(file)}">${t.download}</a>`
    : `<span class="get off">${t.soon}</span>`;
  const req = `<p class="req">${t.req}${file ? `, ${t.ver} ${esc(cfg.version)}` : ""}</p>`;
  // Запись программы на вымышленных данных. Снимает её ui/demo/record.mjs. Без скрипта остаётся обложка и кнопка плеера.
  const clip = (name) => `<figure class="clip"><video src="${t.base}media/${name}-${t.lang}.mp4" poster="${t.base}media/${name}-${t.lang}.jpg" width="1560" height="1050" muted loop playsinline controls preload="none" aria-label="${esc(t.clips[name][0])}"></video>
      <figcaption>${t.clips[name][1]}<button type="button" hidden></button></figcaption></figure>`;
  const max = Math.max(...t.dev.agents.map((a) => a[1]));
  return `<!doctype html>
<html lang="${t.lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${t.title}</title>
<meta name="description" content="${esc(t.desc)}">
<meta property="og:type" content="website">
<meta property="og:title" content="${esc(t.title)}">
<meta property="og:description" content="${esc(t.desc)}">
${url ? `<meta property="og:url" content="${own}">
<meta property="og:image" content="${url}og-${t.lang}.png">
<meta name="twitter:card" content="summary_large_image">
<link rel="canonical" href="${own}">
<link rel="alternate" hreflang="en" href="${url}">
<link rel="alternate" hreflang="ru" href="${url}ru/">
<link rel="alternate" hreflang="x-default" href="${url}">` : ""}
<link rel="icon" href="${t.base}icon.png">
<script>
try {
  var saved = localStorage.getItem("lang");
  ${t.lang === "en" ? `if ((saved || navigator.language || "").slice(0, 2) === "ru") location.replace("ru/" + location.hash);` : `if (saved === "en") location.replace("../" + location.hash);`}
} catch (e) {}
</script>
<link rel="stylesheet" href="${t.base}style.css">
</head>
<body>
<div class="top">
  <header class="wide">
    <a class="logo" href="#top"><img src="${t.base}icon.png" alt="" width="36" height="36">{app}</a>
    <nav>${t.nav.map(([h, x]) => `<a href="${h}">${x}</a>`).join("")}</nav>
    <a class="lang" href="${t.otherHref}" hreflang="${t.other}" lang="${t.other}" data-lang="${t.other}">${t.otherName}</a>
  </header>
  <main id="top" class="hero wide">
    <section class="say">
      <h1>${t.h1}</h1>
      <div><p>${t.lead}</p>${get}${req}</div>
    </section>
    <section class="demo" aria-label="${t.map.label}">
      <div id="map"></div>
      <div class="tell">
        <div><p id="tell" aria-live="polite">${t.map.hint}</p><p class="sample">${t.map.sample}</p></div>
        <button id="clean" type="button"></button>
      </div>
    </section>
  </main>
</div>

<section class="band tour">
  <div class="wide">
    <div class="head"><h2>${t.clips.h}</h2><p>${t.clips.p}</p></div>
    ${clip("map")}
  </div>
</section>

<section id="findings" class="band">
  <div class="wide">
    <div class="head"><h2>${t.find.h}</h2><p>${t.find.p}</p></div>
    <div class="finds">${t.find.rows.map(([name, size, what, then, level]) => `
      <div class="find"><h3>${name}</h3><p>${what}</p><p class="then">${then}</p><span class="tag ${level}">${t.level[level]}</span><b>${n(size)}</b></div>`).join("")}
    </div>
    <p class="also">${t.find.also}</p>
    ${clip("clean")}
  </div>
</section>

<section id="growth" class="band sky">
  <div class="wide">
    <div class="head"><h2>${t.grow.h}</h2><p>${t.grow.p}</p></div>
    <figure>
      <div class="plot" role="img" aria-label="${t.grow.chart}">
        <svg viewBox="0 0 700 100" preserveAspectRatio="none" aria-hidden="true">
          <path class="area" d="M0 96.5 L560 96 C600 95 615 90 632 62 S670 8 700 6 V100 H0Z"/>
          <path class="line" d="M0 96.5 L560 96 C600 95 615 90 632 62 S670 8 700 6"/>
        </svg>
        <b class="a">${t.grow.a}</b><b class="b">${t.grow.b}</b>
        <div class="note"><img src="${t.base}icon.png" alt="" width="40" height="40"><div><p><b>${t.grow.nt}</b><time>${t.grow.now}</time></p><p>${t.grow.nb}</p></div></div>
      </div>
      <div class="days" aria-hidden="true">${t.grow.days.map((d) => `<span>${d}</span>`).join("")}</div>
    </figure>
    ${clip("growth")}
  </div>
</section>

<section id="developers" class="band">
  <div class="wide">
    <h2>${t.dev.h}</h2>
    <div class="two">
      <div><h3>${t.dev.wt}</h3><p>${t.dev.wtp}</p>
        <ul class="trees">${t.dev.trees.map(([name, why, size, tag], i) => `<li class="${i ? "" : "over"}"><div><b>${name}</b><p>${why}</p></div><span>${tag}</span><b>${n(size)}</b></li>`).join("")}</ul>
      </div>
      <div><h3>${t.dev.ag}</h3><p>${t.dev.agp}</p>
        ${t.dev.agents.map(([name, size, parts]) => `<div class="agent"><p><b>${name}</b><b>${n(size)}</b></p>
          <div class="bar" style="width:${(size / max) * 100}%">${parts.map(([, v], i) => `<i class="p${i}" style="flex-grow:${v}"></i>`).join("")}</div>
          <ul>${parts.map(([x, v], i) => `<li><i class="p${i}"></i>${x} <b>${n(v)}</b></li>`).join("")}</ul></div>`).join("")}
      </div>
    </div>
    ${clip("trees")}
  </div>
</section>

<section class="band soft">
  <div class="wide">
    <h2>${t.more.h}</h2>
    <div class="more">${t.more.items.map(([h, p]) => `<div><h3>${h}</h3><p>${p}</p></div>`).join("")}</div>
    ${clip("media")}
  </div>
</section>

<section id="rules" class="band navy">
  <div class="wide">
    <h2>${t.rules.h}</h2>
    <div class="rules">${t.rules.items.map(([h, p]) => `<div><h3>${h}</h3><p>${p}</p></div>`).join("")}</div>
    <p class="note2">${t.rules.note}</p>
  </div>
</section>

<section id="download" class="band last">
  <div class="wide">
    <h2>${t.end.h}</h2>
    <dl>${t.end.figs.map(([v, x]) => `<div><dt>${v}</dt><dd>${x}</dd></div>`).join("")}</dl>
    <div class="fin"><p>${t.end.access}</p><div>${get}${req}</div></div>
    <p class="note2">Homebrew: <code>brew install --cask legostin/tap/cull-desktop</code></p>
  </div>
</section>

<footer class="wide"><p>{app}. ${t.foot}</p>${repo ? `<a href="${esc(repo)}">${t.source}</a>` : ""}<a href="${t.otherHref}" lang="${t.other}" data-lang="${t.other}">${t.otherName}</a></footer>
<script>window.T = ${JSON.stringify({ map: t.map, tiles: t.tiles, level: t.level, gb: t.gb, dec: t.dec, play: t.clips.play, pause: t.clips.pause }).replace(/</g, "\\u003c")}</script>
<script src="${t.base}app.js"></script>
</body>
</html>
`;
}

fs.mkdirSync(path.join(out, "ru"), { recursive: true });
fs.writeFileSync(path.join(out, "index.html"), page(en).replaceAll("{app}", app));
fs.writeFileSync(path.join(out, "ru/index.html"), page(ru).replaceAll("{app}", app));
fs.writeFileSync(path.join(out, ".nojekyll"), "");
console.log("site/public готов" + (file ? "" : ", ссылки на загрузку ещё нет"));

if (process.argv.includes("--serve")) {
  const types = { html: "text/html; charset=utf-8", css: "text/css", js: "text/javascript", png: "image/png", jpg: "image/jpeg", mp4: "video/mp4" };
  http.createServer((q, r) => {
    let p = path.join(out, path.normalize(decodeURIComponent(new URL(q.url, "http://x").pathname)));
    if (p.endsWith("/")) p += "index.html";
    if (!p.startsWith(out) || !fs.existsSync(p) || fs.statSync(p).isDirectory()) return r.writeHead(404).end("404");
    r.writeHead(200, { "content-type": types[p.split(".").pop()] || "text/plain", "cache-control": "no-store" }).end(fs.readFileSync(p));
  }).listen(4179, "127.0.0.1", () => console.log("http://localhost:4179"));
}
