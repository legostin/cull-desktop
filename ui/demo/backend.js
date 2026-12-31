/* Вымышленный Mac вместо настоящей программы: одно дерево папок, из него считается всё остальное.
   Нужен только для записи анимаций (record.mjs), в сборку не попадает. */
(() => {
  const q = new URLSearchParams(location.search), HOME = "/Users/demo", G = 1e9, DAY = 86400;
  const now = Math.floor(Date.now() / 1000);
  // Размеры в ГБ. Вид содержимого наследуется от папки: [вид, что внутри] или [вид, размер].
  const TREE = {
    projects: ["code", {
      "render-engine": { target: ["build", { debug: { deps: 17.4, incremental: 9.8, build: 3.1 }, release: { deps: 12.6, build: 5.1 } }], assets: ["three_d", 3.2], ".git": ["git", 2.1], src: 0.1 },
      "shop-app": { node_modules: ["deps", { next: 3.6, typescript: 2.2, "@swc": 1.9, webpack: 1.4, sharp: 1.2, other: 2.1 }], ".next": ["build", 3.1], ".git": ["git", 1.2], src: 0.2 },
      "video-course": ["video", { raw: { "lesson-01.mov": 6.4, "lesson-02.mov": 5.8, "lesson-03.mov": 4.6 }, exports: { "lesson-01.mp4": 2.9, "lesson-02.mp4": 2.6 } }],
      atlas: { Pods: ["deps", 2.2], ".git": ["git", 1.4], Sources: 0.3 },
      worktrees: { "feature-login": 6.8, "new-parser": 4.1, "fix-search": 3.6, "spike-gpu": 3.2, "old-checkout": 2.7 },
    }],
    Library: ["other", {
      Developer: ["build", { Xcode: { DerivedData: { "Atlas-bqfzwk": 14.3, "Notes-ahxkgd": 4.2 }, Archives: { "Atlas 2.1": 3.4 } } }],
      Caches: ["cache", { "com.example.browser": 6.2, "com.example.music": 3.4, "com.example.maps": 1.8, "com.example.mail": 1.1 }],
      "Application Support": { MobileSync: { Backup: { "iPhone": 11.3 } }, Studio: 5.2, Messenger: 4.1 },
      Containers: ["data", { "com.example.notes": 4.6, "com.example.podcasts": 3.9 }],
      Logs: ["log", { Studio: 0.9 }],
    }],
    Movies: ["video", { "Holiday 2025": { "beach.mov": 13.2, "mountains.mov": 11.1, "city.mov": 6.7 }, Drone: { "flight-1.mov": 9.6, "flight-2.mov": 7.4 }, Clips: 5.8 }],
    Pictures: ["image", { "Photos Library": 42, Wallpapers: 2.1 }],
    ".ollama": ["ai_model", { models: 19 }],
    ".npm": ["cache", { _cacache: 5.1 }],
    ".cargo": ["cache", { registry: { cache: 2.6 } }],
    Documents: ["document", { Scans: 8.7, Work: 6.9 }],
    Downloads: ["archive", { "studio-installer.dmg": 2.4, "photos-export.zip": 1.8, "dataset.csv": 1.2 }],
    Music: ["audio", { Library: 11.5 }],
  };
  const nodes = new Map();
  const grow = (path, spec, kind) => {
    if (Array.isArray(spec)) [kind, spec] = spec;
    const n = { path, name: path.split("/").pop(), kind, kids: [], size: 0, dir: typeof spec === "object" || !/\.\w{2,4}$/.test(path) };
    nodes.set(path, n);
    if (typeof spec === "number") n.size = Math.round(spec * G);
    else for (const [k, v] of Object.entries(spec)) { const c = grow(`${path}/${k}`, v, kind); n.kids.push(c); }
    return n;
  };
  const root = { path: "/", name: "", kind: "other", kids: [], size: 0, dir: true };
  nodes.set("/", root);
  const users = { path: "/Users", name: "Users", kind: "other", kids: [grow(HOME, TREE, "other")], size: 0, dir: true };
  nodes.set("/Users", users);
  root.kids = [users, grow("/Applications", ["app", { "Studio.app": 9.4, "Maps Pro.app": 4.8, "Notes.app": 2.6, "Player.app": 1.9 }])];
  const add = (n) => (n.kids.length ? (n.size = n.kids.reduce((a, k) => a + add(k), 0)) : n.size);
  add(root);

  const OUT = [["system", 36 * G]], TOTAL = 494 * G;
  let trash = 1.4 * G;
  const used = () => root.size + OUT[0][1] + trash;
  const at = (p) => nodes.get(p);
  const m = (code, args) => ({ code, args });
  const item = (path, title, kind, level, what, why, days, more = {}) => ({ path: `${HOME}/${path}`, title, kind, size: at(`${HOME}/${path}`).size, mtime: now - days * DAY, level, what, why, branch: null, picked: level === "safe" && kind !== "worktree", done: false, busy: null, ...more });
  const P = "projects/", L = "Library/";
  const tree = (name, why, days, more) => item(`${P}worktrees/${name}`, name, "worktree", more?.done ? "safe" : "review", m("what.worktree"), why, days, { branch: name, ...more });
  let junk = [
    item(P + "render-engine/target", "render-engine/target", "artifact", "safe", m("what.build", { name: "render-engine" }), [m("why.rebuild")], 14),
    item(P + "shop-app/node_modules", "shop-app/node_modules", "artifact", "safe", m("what.node_modules", { name: "shop-app" }), [m("why.reinstall")], 21),
    item(P + "shop-app/.next", "shop-app/.next", "artifact", "safe", m("what.build", { name: "shop-app" }), [m("why.rebuild")], 21),
    item(P + "atlas/Pods", "atlas/Pods", "artifact", "review", m("what.pods", { name: "atlas" }), [m("why.active"), m("why.reinstall")], 1),
    item(L + "Developer/Xcode/DerivedData/Atlas-bqfzwk", "Atlas-bqfzwk", "xcode", "safe", m("what.derived", { name: "Atlas" }), [m("why.rebuild")], 9),
    item(L + "Developer/Xcode/DerivedData/Notes-ahxkgd", "Notes-ahxkgd", "xcode", "safe", m("what.derived", { name: "Notes" }), [m("why.rebuild")], 40),
    item(L + "Developer/Xcode/Archives/Atlas 2.1", "Atlas 2.1", "xcode", "review", m("what.archive", { name: "Atlas 2.1" }), [m("why.archives")], 62),
    ...[["browser", 0], ["music", 2], ["maps", 5], ["mail", 1]].map(([n, d]) => item(`${L}Caches/com.example.${n}`, `com.example.${n}`, "app_cache", "safe", m("what.app_cache", { name: `com.example.${n}` }), [m("why.app_cache")], d)),
    item(".npm/_cacache", "npm", "dev_cache", "safe", m("what.packages", { name: "npm" }), [m("why.redownload")], 3),
    item(".cargo/registry/cache", "Cargo registry/cache", "dev_cache", "safe", m("what.packages", { name: "Cargo registry/cache" }), [m("why.redownload")], 6),
    item(L + "Application Support/MobileSync/Backup/iPhone", "iPhone", "backup", "review", m("what.backup"), [m("why.backup")], 48),
    item(L + "Logs/Studio", "Studio", "logs", "safe", m("what.logs", { name: "Studio" }), [m("why.logs")], 4),
    item("Downloads/studio-installer.dmg", "studio-installer.dmg", "download", "review", m("what.installer"), [m("why.installer")], 75),
    item("Downloads/photos-export.zip", "photos-export.zip", "download", "review", m("what.installer"), [m("why.installer")], 51),
    tree("feature-login", [m("wt.clean"), m("wt.merged", { branch: "main" })], 12, { done: true }),
    tree("fix-search", [m("wt.clean"), m("wt.merged", { branch: "main" })], 19, { done: true }),
    tree("old-checkout", [m("wt.clean"), m("wt.merged", { branch: "main" })], 44, { done: true }),
    tree("new-parser", [m("wt.dirty", { n: "3" })], 1),
    tree("spike-gpu", [m("wt.unpushed", { n: "2" })], 8),
  ];
  const big = () => [["Movies/Holiday 2025/beach.mov", 160], ["Movies/Drone/flight-1.mov", 210]].map(([p, d]) => item(p, p.split("/").pop(), "big_file", "review", m("what.big_file"), [m("why.big_file")], d));

  const drop = (path) => {
    const n = at(path);
    if (!n) return 0;
    for (const p of nodes.values()) p.kids = p.kids.filter((k) => k !== n);
    for (const k of [...nodes.keys()]) if (k === path || k.startsWith(path + "/")) nodes.delete(k);
    add(root);
    junk = junk.filter((i) => i.path !== path);
    trash += n.size;
    return n.size;
  };
  const kinds = (n) => {
    const by = new Map();
    const walk = (x) => (x.kids.length ? x.kids.forEach(walk) : by.set(x.kind, (by.get(x.kind) ?? 0) + x.size));
    walk(n);
    return [...by].map(([kind, size]) => ({ kind, size })).sort((a, b) => b.size - a.size);
  };

  // Та же раскладка, что в crates/core/src/layout.rs.
  const squarify = (areas, x, y, w, h) => {
    const out = [];
    for (let i = 0; i < areas.length; ) {
      const side = Math.max(1e-6, Math.min(w, h));
      let sum = 0, worst = Infinity, j = i;
      while (j < areas.length) {
        const s = sum + areas[j], r = Math.max((side * side * areas[i]) / (s * s), (s * s) / (side * side * areas[j]));
        if (r > worst) break;
        [sum, worst] = [s, r];
        j++;
      }
      const thick = sum / side;
      let at = 0;
      for (const a of areas.slice(i, j)) {
        const len = a / thick;
        out.push(w >= h ? [x, y + at, thick, len] : [x + at, y, len, thick]);
        at += len;
      }
      if (w >= h) { x += thick; w = Math.max(0, w - thick); } else { y += thick; h = Math.max(0, h - thick); }
      i = j;
    }
    return out;
  };
  const treemap = ({ path, w, h }) => {
    const marks = new Map(junk.map((i) => [i.path, i.level === "safe" ? 2 : 1]));
    const locked = (p) => ["Pictures", "Documents/Work"].some((x) => p === `${HOME}/${x}` || p.startsWith(`${HOME}/${x}/`));
    const outside = path === "/" ? OUT : [], out = [], queue = [[at(path), -1, 0, [0, 0, w, h], 0]];
    while (queue.length) {
      const [n, up, depth, [x, y, w, h], mark] = queue.shift();
      const kids = [...n.kids.map((k) => ({ k, size: k.size })), ...(up < 0 ? outside.map(([tag, size]) => ({ tag, size })) : [])].sort((a, b) => b.size - a.size);
      const total = kids.reduce((a, k) => a + k.size, 0);
      if (!total || w < 4 || h < 4) continue;
      const boxes = squarify(kids.map((k) => (k.size * w * h) / total), x, y, w, h);
      kids.forEach(({ k, tag, size }, i) => {
        const [rx, ry, rw, rh] = boxes[i];
        if (rw < 2 || rh < 2) return;
        const mm = Math.max(mark, k ? (marks.get(k.path) ?? 0) : 0);
        out.push({ name: k?.name ?? "", tag: tag ?? null, up, depth, x: rx, y: ry, w: rw, h: rh, size, dir: !!k?.dir, junk: mm, held: !!k && locked(k.path) });
        if (k?.kids.length && rw > 28 && rh > 34) queue.push([k, out.length - 1, depth + 1, [rx + 2, ry + 18, rw - 4, rh - 20], mm]);
      });
    }
    return { path, size: at(path).size, rects: out, outside };
  };

  // Ровная неделя, а в последние часы сняли видеокурс.
  const wave = (i) => Math.sin(i * 0.9) * 0.5 + Math.sin(i * 0.37) * 0.8;
  const history = ({ days }) => {
    const n = days === 1 ? 97 : 169, end = used() / G, span = days * DAY;
    return Array.from({ length: n }, (_, i) => {
      const left = ((n - 1 - i) / (n - 1)) * span, rise = Math.max(0, Math.min(1, (left - 0.12 * DAY) / (0.35 * DAY)));
      return { ts: now - Math.round(left), value: Math.round((end - rise * 21 - (left / DAY) * 1.1 + (left ? wave(i) * 0.35 : 0)) * G) };
    });
  };
  const change = (path, before, causes = [], size) => ({ path: `${HOME}/${path}`, before: Math.round(before * G), now: size ?? at(`${HOME}/${path}`)?.size ?? 0, repo: path.split("/").length === 2 && path.startsWith("projects"), causes: causes.map(([name, s, kind]) => ({ name, size: s * G, kind })) });
  const grown = (days) => [
    change("projects/video-course", 0, [["raw", 16.8, "video"], ["exports", 5.5, "video"]]),
    ...(days > 1 ? [change("Movies/Drone", 9.6, [["flight-2.mov", 7.4, "video"]]), change("Library/Caches/com.example.browser", 3.1)] : [change("Library/Caches/com.example.browser", 5.1)]),
  ].filter((g) => g.now - g.before > 3e8);

  const settings = { lang: "auto", lang_now: q.get("lang") || "en", theme: "auto", notify: true, tray_title: true, rule: { gb: 5, percent: 20, both: true, hours: 24 }, quiet: [], shield: { keys: true, photos: true, bases: true, own: [] }, low_gb: 20, age: { all: 0, kinds: {} }, auto: { on: false, days: 14, free_gb: 0 }, update: true, login: true };
  const inner = (kind, path, title, size, days, level, what, why, extra = {}) => ({ path, title, kind, size: Math.round(size * G), mtime: now - days * DAY, level, what, why: [m(why)], branch: null, picked: false, done: false, busy: null, ...extra });
  let direct = [
    inner("model", "ollama:registry.ollama.ai/library/sample/8b", "sample:8b", 12.4, 33, "review", m("what.model", { name: "sample:8b" }), "why.model"),
    inner("model", "ollama:registry.ollama.ai/library/sample/3b", "sample:3b", 6.6, 90, "review", m("what.model", { name: "sample:3b" }), "why.model"),
    inner("vm", HOME + "/Parallels/Test.pvm", "Test, Parallels", 38, 60, "blocked", m("what.vm", { name: "Test, Parallels" }), "why.vm"),
    inner("dump", HOME + "/projects/shop-app/backup.sql.gz", "backup.sql.gz", 1.8, 120, "review", m("what.dump", { name: "shop-app" }), "why.dump"),
    inner("logs", HOME + "/projects/shop-app/server.log", "server.log", 0.9, 1, "review", m("what.log_file", { name: "shop-app" }), "why.log_file", { busy: "node" }),
    inner("capture", HOME + "/Desktop/Screen Recording 1.mov", "Screen Recording 1.mov", 0.7, 45, "review", m("what.recording"), "why.capture"),
    inner("docker", "docker:cache", "Build cache", 11.2, 6, "safe", m("what.docker_cache"), "why.docker_cache"),
    inner("docker", "docker:image/1", "shop-app:dev", 2.4, 70, "review", m("what.docker_image"), "why.docker_image"),
    inner("docker", "docker:image/2", "4f1c9a7be210", 1.3, 95, "safe", m("what.docker_dangling"), "why.docker_dangling"),
    inner("docker", "docker:volume/1", "shop_pgdata", 3.1, 210, "blocked", m("what.docker_volume"), "why.docker_volume"),
    inner("simulator", "simulator:runtime/1", "iOS 18.4", 7.9, 130, "review", m("what.sim_runtime", { name: "iOS 18.4" }), "why.sim_runtime"),
    inner("simulator", "simulator:device/1", "iPhone 15, iOS 17.2", 2.2, 240, "safe", m("what.sim_lost", { name: "iPhone 15, iOS 17.2" }), "why.sim_lost"),
  ];
  const aged = (v) => v.map((i) => {
    const days = i.kind === "trash" ? 0 : settings.age.kinds[i.kind] ?? settings.age.all, young = days > 0 && now - i.mtime < days * DAY;
    return { ...i, young, picked: i.picked && !young };
  });
  const search = ({ text }) => {
    const words = text.toLowerCase().split(/\s+/).filter(Boolean);
    const v = [...nodes.values()].filter((n) => n.name && words.length && words.every((w) => n.name.toLowerCase().includes(w)));
    return { hits: v.map((n, i) => ({ path: n.path, size: n.size, mtime: now - (i + 1) * 5 * DAY, dir: !!n.dir })).sort((a, b) => b.size - a.size), total: v.length };
  };
  /** Условные снимки: небо и горы разных цветов. */
  const thumb = ({ path }) => {
    const n = [...path].reduce((a, c) => (a * 31 + c.charCodeAt(0)) % 360, 7);
    return "data:image/svg+xml," + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 214"><linearGradient id="g" x2="0" y2="1"><stop stop-color="hsl(${n} 60% 62%)"/><stop offset="1" stop-color="hsl(${(n + 40) % 360} 70% 86%)"/></linearGradient><path fill="url(#g)" d="M0 0h320v214H0z"/><circle cx="${60 + (n % 200)}" cy="58" r="20" fill="#fff" opacity=".8"/><path fill="hsl(${n} 32% 38%)" d="M0 214V150l70-60 60 56 58-76 132 100v44z"/></svg>`);
  };
  const slice = ({ kinds, files }) => {
    const all = [...nodes.values()].filter((n) => n.name && kinds.includes(n.kind)), inner = new Set(all.flatMap((n) => n.kids));
    const v = all.filter((n) => (files ? !n.dir : !inner.has(n)));
    return { total: all.filter((n) => !n.kids.length).reduce((a, n) => a + n.size, 0), pieces: v.map((n, i) => ({ path: n.path, size: n.size, mtime: now - (i + 1) * 9 * DAY, dir: !!n.dir, loose: false })).sort((a, b) => b.size - a.size).slice(0, 40) };
  };
  const out = (path) => ({ path, size: drop(path), error: null, soft: [] });
  const icons = window.parent.ICONS ?? {};
  const api = {
    settings: () => settings,
    status: () => ({ disk: { total: TOTAL, used: used(), free: TOTAL - used() }, files: 1284306, outside: OUT, scanned_at: now - 120, scanning: false, ready: true, full_access: true, home: HOME, reclaim: junk.filter((i) => i.picked && i.level === "safe").reduce((a, i) => a + i.size, 0), trash, low: false, forecast: { state: "full", days: 41, per_day: 1.6 * G } }),
    version: () => ({ now: "0.3.0", new: null, notes: null }),
    icon: ({ key }) => icons[key.endsWith(".app") ? "app" : key] ?? icons[""] ?? "",
    junk: () => aged(junk), big_files: () => aged(big()), direct: () => ({ items: aged(direct), asleep: false }), set_age: ({ age }) => { settings.age = age; }, search, slice, thumb, search_small: () => ({ hits: [], total: 0 }), denied: () => [], alerts: () => [[now - 5400, { growth: grown(1)[0] }]].filter((a) => a[1].growth?.causes.length),
    treemap, inside: ({ path }) => ({ kinds: kinds(at(path)), children: at(path).kids.map((k, i) => ({ name: k.name, size: k.size, files: 100, mtime: now - (i + 1) * 3 * DAY, dir: k.dir, denied: false })).sort((a, b) => b.size - a.size) }),
    copies: ({ path }) => [path.includes(".dmg") || path.includes(".ollama") ? { level: "maybe", list: [m("copy.web", { host: "example.com" })] } : path.includes("Pods") ? { level: "yes", list: [m("copy.git")] } : { level: "no", list: [m("copy.none")] }, null],
    history, growth: ({ days }) => [now - days * DAY, grown(days)],
    changes: ({ days }) => ({ since: now - days * DAY, before: history({ days })[0].value, now: used(), grown: grown(days), shrunk: days > 1 ? [change("Downloads", 9.8), change("Library/Logs/Studio", 2.3)] : [] }),
    cloud_jobs: () => [], google_link: () => null,
    clean: async ({ paths }) => { await new Promise((r) => setTimeout(r, 350)); const gone = direct.filter((i) => paths.includes(i.path)); direct = direct.filter((i) => !gone.includes(i)); return paths.map((p) => { const i = gone.find((x) => x.path === p); return i ? { path: p, size: i.size, error: null, soft: [] } : out(p); }); },
    trash_path: ({ path }) => out(path),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = {
    invoke: async (cmd, args) => (cmd.startsWith("plugin:") ? 1 : api[cmd] ? structuredClone(await api[cmd](args ?? {})) : null),
    transformCallback: () => 1,
  };
})();
