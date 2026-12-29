{
  const T = window.T;
  // Вымышленный диск, размеры в гигабайтах. Третье поле: safe или review и ключ объяснения.
  const disk = [
    ["projects", [["render-engine/target", 31.2, "safe", "target"], ["shop-app/node_modules", 18.4, "safe", "deps"], ["video-course", 26], ["shop-app", 9], ["feature-login", 6.8, "review", "tree"], ["", 5]]],
    ["Library", [["Application Support", 34], ["DerivedData", 22.3, "safe", "derived"], ["Caches", 14.6, "safe", "caches"], ["Backup", 11.3, "review", "backup"], ["", 5]]],
    ["Movies", [["Holiday 2025", 31], ["Drone", 17], ["", 6]]],
    ["Pictures", [["Photos Library", 42], ["", 4]]],
    [".ollama", [["models", 19, "review", "models"]]],
    ["Documents", [["Scans", 9], ["Work", 7]]],
  ];
  const sum = (d) => (Array.isArray(d[1]) ? d[1].reduce((a, c) => a + c[1], 0) : d[1]);
  const gb = (v) => (Math.round(v * 10) / 10 + "").replace(".", T.dec) + "\u00a0" + T.gb;
  const map = document.getElementById("map"), tell = document.getElementById("tell"), clean = document.getElementById("clean");
  const total = disk.flatMap((d) => d[1]).reduce((a, c) => a + (c[2] === "safe" ? c[1] : 0), 0);
  let gone = false, open = "";

  // Квадратичная раскладка: ряд растёт, пока плитки становятся ближе к квадрату.
  function lay(list, x, y, w, h, put) {
    list = [...list].sort((a, b) => sum(b) - sum(a));
    let left = list.reduce((a, d) => a + sum(d), 0);
    while (list.length) {
      const side = Math.min(w, h), k = (w * h) / left;
      const worst = (row) => { const s = row.reduce((a, d) => a + sum(d) * k, 0); return Math.max(...row.map((d) => { const v = sum(d) * k; return Math.max((side * side * v) / (s * s), (s * s) / (side * side * v)); })); };
      let n = 1;
      while (n < list.length && worst(list.slice(0, n + 1)) <= worst(list.slice(0, n))) n++;
      const row = list.splice(0, n), s = row.reduce((a, d) => a + sum(d), 0), thick = (s * k) / side;
      let at = 0;
      for (const d of row) {
        const len = (sum(d) / s) * side;
        w >= h ? put(d, x, y + at, thick, len) : put(d, x + at, y, len, thick);
        at += len;
      }
      w >= h ? ((x += thick), (w -= thick)) : ((y += thick), (h -= thick));
      left -= s;
    }
  }
  function tile(d, x, y, w, h, i) {
    const dir = Array.isArray(d[1]), e = document.createElement(d[2] ? "button" : "div"), g = dir ? 4 : 2;
    e.className = "t" + (dir ? " dir" : "") + (d[2] === "safe" && gone ? " gone" : "");
    Object.assign(e.style, { left: x + g + "px", top: y + g + "px", width: Math.max(0, w - 2 * g) + "px", height: Math.max(0, h - 2 * g) + "px" });
    if (!dir) e.style.setProperty("--c", d[2] === "safe" ? "var(--orange)" : d[2] ? "var(--peach)" : `var(--t${1 + (i % 3)})`);
    const name = d[0] || T.map.small;
    if (w > 42 && h > 26) {
      const s = document.createElement("span"), b = document.createElement("b");
      b.textContent = name;
      s.append(b);
      if (w > name.length * 7.2 + 62) s.append(gb(sum(d)));
      e.append(s);
    }
    if (d[2]) {
      e.type = "button";
      e.dataset.key = d[3];
      e.dataset.level = d[2];
      e.setAttribute("aria-label", `${name}, ${gb(d[1])}`);
      e.setAttribute("aria-pressed", String(open === d[3]));
      e.onclick = () => { open = d[3]; mark(); explain(d); };
    }
    map.append(e);
  }
  function draw() {
    map.replaceChildren();
    lay(disk, -4, -4, map.clientWidth + 8, map.clientHeight + 8, (d, x, y, w, h) => {
      tile(d, x, y, w, h, 0);
      lay(d[1], x + 8, y + 30, w - 16, h - 38, (c, a, b, cw, ch) => tile(c, a, b, cw, ch, d[1].indexOf(c)));
    });
  }
  function mark() {
    for (const e of map.querySelectorAll("button")) {
      e.setAttribute("aria-pressed", String(e.dataset.key === open));
      e.classList.toggle("gone", gone && e.dataset.level === "safe");
    }
  }
  function say(bold, rest) {
    const b = document.createElement("b");
    b.textContent = bold;
    tell.replaceChildren(b, " " + rest);
  }
  const explain = (d) => say(`${d[0]}, ${gb(d[1])}. ${T.level[d[2]]}.`, T.tiles[d[3]].join(" "));
  function button() {
    clean.textContent = gone ? T.map.back : T.map.clean.replace("{n}", gb(total));
    clean.className = gone ? "back" : "";
  }
  clean.onclick = () => {
    gone = !gone;
    open = "";
    mark();
    button();
    gone ? say(T.map.done.replace("{n}", gb(total)) + ".", T.map.doneHint) : (tell.textContent = T.map.hint);
  };
  for (const a of document.querySelectorAll("[data-lang]"))
    a.addEventListener("click", () => { try { localStorage.setItem("lang", a.dataset.lang); } catch {} });
  button();
  const ro = new ResizeObserver(draw);
  ro.observe(map);
}

// Записи программы идут, только пока их видно. Если человек просил меньше движения, ждём его нажатия.
(() => {
  const calm = matchMedia("(prefers-reduced-motion: reduce)");
  const seen = new IntersectionObserver((all) => all.forEach(({ target: v, isIntersecting }) => {
    if (!isIntersecting) v.pause();
    else if (!v.dataset.off && !(calm.matches && !v.dataset.on)) v.play().catch(() => {});
  }), { threshold: 0.35 });
  for (const v of document.querySelectorAll(".clip video")) {
    const b = v.parentElement.querySelector("button");
    const face = () => { b.textContent = v.paused ? T.play : T.pause; };
    v.controls = false;
    b.hidden = false;
    b.onclick = () => {
      if (v.paused) { delete v.dataset.off; v.dataset.on = 1; v.play().catch(() => {}); }
      else { v.dataset.off = 1; v.pause(); }
    };
    v.onplay = v.onpause = face;
    face();
    seen.observe(v);
  }
})();
