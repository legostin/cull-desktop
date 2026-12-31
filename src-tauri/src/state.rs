//! Состояние приложения и фоновая работа.
use crate::{access, i18n, notify, programs, tidy, tray, update};
use safer_core::grow::Rule;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use safer_core::age::Age;
use safer_core::agents::{self, Agent};
use safer_core::dupes::Group;
use safer_core::engine::{Engine, Kept};
use safer_core::msg::Msg;
use safer_core::grow::{self, Growth};
use safer_core::guard::{Guard, Shield};
use safer_core::history::History;
use safer_core::junk::{self, GitCache, Item, Level};
use safer_core::{capture, docker, ollama, simulators};
use safer_core::{now, sys};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering::*};
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// Особое правило отслеживаемой папки. Нет правила: действует общее.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "mode", rename_all = "lowercase")]
pub enum FolderRule {
    Own(Rule),
    Off,
}
/// Папка, о росте которой не сообщаем: навсегда (0) или до указанного времени.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Quiet {
    pub path: String,
    pub until: i64,
}
type Dirs = Vec<(String, u64)>;

pub struct App {
    pub home: String,
    pub engine: Engine,
    pub history: Mutex<History>,
    pub git: GitCache,
    /// Версия дерева, последние находки и время, когда они сделаны.
    pub junk: Mutex<(u64, Vec<Item>, i64)>,
    /// Размеры за последний час. Держим в памяти, чтобы не писать на диск каждые десять минут.
    pub recent: Mutex<VecDeque<(i64, Dirs)>>,
    pub full_access: AtomicBool,
    pub cleaning: AtomicBool,
    /// Сколько удалений идёт прямо сейчас и пора ли им остановиться: программа закрывается.
    pub hands: AtomicUsize,
    pub leaving: AtomicBool,
    pub reclaim: AtomicU64,
    /// Последний поиск дубликатов.
    pub dupes: Mutex<Vec<Group>>,
    pub dupes_stop: AtomicBool,
    /// Docker и симуляторы: когда спрашивали и что они ответили.
    pub direct: Mutex<(i64, Vec<Item>)>,
    /// Номер последнего поиска мелких файлов: новый останавливает прежний.
    pub search: AtomicU64,
    sampled: AtomicI64,
}
#[derive(Serialize, Default)]
pub struct Changes {
    /// Время точки сравнения. 0 — сравнивать пока не с чем.
    since: i64,
    before: Option<u64>,
    now: u64,
    grown: Vec<Growth>,
    shrunk: Vec<Growth>,
}
pub type Shared = Arc<App>;

/// Идёт удаление, которое ждёт человек. Пока знак жив, диск работает на полной скорости,
/// а выход из программы ждёт конца текущего объекта.
pub struct Hand<'a> {
    app: &'a App,
    alone: bool,
    _hurry: Option<sys::Hurry>,
}
impl Drop for Hand<'_> {
    fn drop(&mut self) {
        if self.alone {
            self.app.cleaning.store(false, Release);
        }
        self.app.hands.fetch_sub(1, AcqRel);
    }
}

const DAY: i64 = 86_400;
/// Замер раз в 10 минут; в отладочной сборке период можно сократить для проверки.
fn sample_every() -> i64 {
    let quick = std::env::var("SPACE_SAFER_SAMPLE").ok().filter(|_| cfg!(debug_assertions));
    quick.and_then(|v| v.parse().ok()).unwrap_or(600)
}
const DIRS_EVERY: i64 = 6 * 3600;

impl App {
    pub fn new(data: PathBuf) -> Result<App, Box<dyn std::error::Error>> {
        std::fs::create_dir_all(&data)?;
        let home = std::env::var("HOME")?;
        // Корень можно сузить переменной: так приложение проверяется на тестовой папке.
        let root = std::env::var("SPACE_SAFER_ROOT")
            .unwrap_or_else(|_| safer_core::tree::DATA_VOLUME.to_string());
        let full = access::full(&home);
        let history = History::open(&data.join("history.db"))?;
        let open = history.get("open_folders").ok().flatten().and_then(|v| serde_json::from_str::<Vec<String>>(&v).ok());
        let engine =
            Engine::new(&root, access::skip(&home, full, &open.unwrap_or_default()), data.join("tree.bin"));
        Ok(App {
            home,
            engine,
            history: Mutex::new(history),
            git: GitCache::default(),
            junk: Mutex::new((u64::MAX, vec![], 0)),
            recent: Default::default(),
            full_access: AtomicBool::new(full),
            cleaning: AtomicBool::new(false),
            hands: AtomicUsize::new(0),
            leaving: AtomicBool::new(false),
            reclaim: AtomicU64::new(0),
            dupes: Default::default(),
            dupes_stop: AtomicBool::new(false),
            direct: Default::default(),
            search: AtomicU64::new(0),
            sampled: AtomicI64::new(0),
        })
    }

    pub fn setting(&self, key: &str, default: &str) -> String {
        self.history.lock().get(key).ok().flatten().unwrap_or_else(|| default.into())
    }
    pub fn json<T: serde::de::DeserializeOwned + Default>(&self, key: &str) -> T {
        serde_json::from_str(&self.setting(key, "")).unwrap_or_default()
    }
    pub fn store(&self, key: &str, v: &impl Serialize) -> Result<(), Msg> {
        let v = serde_json::to_string(v).map_err(Msg::os)?;
        self.history.lock().set(key, &v).map_err(Msg::os)
    }
    pub fn rule(&self) -> Rule {
        self.json::<Rule>("rule").tidy()
    }
    pub fn folder_rules(&self) -> BTreeMap<String, FolderRule> {
        self.json("folder_rules")
    }
    /// Действующие исключения: истёкшие паузы не возвращаются.
    pub fn quiet(&self) -> Vec<Quiet> {
        let mut v: Vec<Quiet> = self.json("quiet");
        v.retain(|q| q.until == 0 || q.until > now());
        v
    }

    /// Что защищено. Если список не прочитался, это ошибка, а не пустой список: удалять тогда нельзя ничего.
    pub fn shield(&self) -> Result<Shield, Msg> {
        match self.history.lock().get("shield") {
            Ok(None) => Ok(Shield::default()),
            Ok(Some(v)) => serde_json::from_str::<Shield>(&v).map(Shield::tidy).map_err(|_| "shield.lost".into()),
            Err(_) => Err("shield.lost".into()),
        }
    }
    /// Проверка перед удалением: с защитой, какой её задал человек прямо сейчас.
    pub fn guard(&self) -> Result<Guard, Msg> {
        Ok(Guard::new(&self.home, self.shield()?))
    }

    /// Начинает удаление. `alone`: пока оно идёт, вторую очистку не начинаем. `front`: его ждёт человек.
    pub fn hand(&self, alone: bool, front: bool) -> Result<Hand<'_>, Msg> {
        self.hands.fetch_add(1, AcqRel);
        if self.leaving.load(Acquire) || (alone && self.cleaning.swap(true, AcqRel)) {
            self.hands.fetch_sub(1, AcqRel);
            return Err("err.busy".into());
        }
        Ok(Hand { app: self, alone, _hurry: front.then(sys::Hurry::new) })
    }
    /// Программа закрывается: удаление останавливается на границе объекта, и запись о нём успевает попасть в журнал.
    pub fn leave(&self) {
        self.leaving.store(true, Release);
        let since = Instant::now();
        while self.hands.load(Acquire) > 0 && since.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn age(&self) -> Age {
        self.json::<Age>("age").tidy()
    }
    /// То, что лежит внутри Docker и симуляторов. Спрашивать их долго, поэтому ответ помним две минуты.
    pub fn direct(&self) -> Vec<Item> {
        let mut d = self.direct.lock();
        if now() - d.0 > 120 {
            let v = std::thread::scope(|s| {
                let sim = s.spawn(simulators::find);
                let mut v = docker::find(&self.home);
                v.extend(ollama::find(&self.home));
                v.extend(sim.join().unwrap_or_default());
                v
            });
            *d = (now(), v);
        }
        let mut v = d.1.clone();
        drop(d);
        self.age().apply(&mut v, now());
        v
    }

    /// Когда предупреждать о нехватке места, в гигабайтах. 0: решаем сами по размеру диска.
    pub fn low_gb(&self) -> u64 {
        self.setting("low_gb", "0").parse().unwrap_or(0)
    }
    fn low_limit(&self, total: u64) -> u64 {
        match self.low_gb() {
            0 => (total / 20).min(20_000_000_000),
            n => n * 1_000_000_000,
        }
    }
    pub fn is_low(&self, d: &sys::DiskSpace) -> bool {
        d.total > 0 && d.free < self.low_limit(d.total)
    }

    pub fn disk(&self) -> sys::DiskSpace {
        sys::disk_space(&self.engine.root).unwrap_or_default()
    }

    /// Занятое место, которого нет в дереве: другие тома macOS и то, что нам не показали.
    pub fn outside(&self) -> Vec<(&'static str, u64)> {
        let root = &self.engine.root;
        let seen = self.engine.tree.read().nodes.first().map_or(0, |n| n.size);
        match sys::volume_used(root) {
            Some(data) if root == safer_core::tree::DATA_VOLUME && seen > 0 => vec![
                ("system", self.disk().used.saturating_sub(data)),
                ("hidden", data.saturating_sub(seen)),
            ],
            _ => vec![],
        }
    }

    /// Находки для текущего состояния дерева. Дорогая часть (git) кешируется.
    /// Находки не старше `fresh` секунд годятся, даже если дерево с тех пор изменилось.
    pub fn find_junk(&self, fresh: i64) -> Vec<Item> {
        let epoch = self.engine.epoch.load(Acquire);
        let ready = {
            let j = self.junk.lock();
            (j.0 == epoch || (j.0 != u64::MAX && now() - j.2 < fresh)).then(|| j.1.clone())
        };
        let mut v = ready.unwrap_or_else(|| {
            let mut v = junk::find(&self.engine.tree.read(), &self.home, now());
            junk::judge_worktrees(&mut v, &self.git, now());
            let closed = self.engine.skipped();
            let dirs: Vec<String> = programs::capture_dirs(&self.home).into_iter().filter(|d| !closed.iter().any(|c| safer_core::guard::inside(d, c))).collect();
            v.extend(capture::find(&dirs, &self.home, programs::recording_names(), now()));
            v.sort_by_key(|i| std::cmp::Reverse(i.size));
            programs::name_items(self, &mut v);
            *self.junk.lock() = (epoch, v.clone(), now());
            v
        });
        // Программы открывают и закрывают чаще, чем меняется дерево, поэтому это не кешируем.
        programs::mark_busy(&mut v);
        // Настройку защиты меняют в любой момент, поэтому и её смотрим каждый раз.
        let shield = self.shield();
        for i in v.iter_mut().filter(|i| !matches!(i.kind, junk::Kind::Trash | junk::Kind::Vm)) {
            if let Some(m) = shield.as_ref().map_or_else(|e| Some(e.clone()), |s| s.place(&i.path, &self.home)) {
                (i.level, i.picked, i.done, i.why) = (Level::Blocked, false, false, vec![m]);
            }
        }
        self.age().apply(&mut v, now());
        self.reclaim.store(total(&v), Release);
        v
    }

    pub fn agents(&self) -> Vec<Agent> {
        let trees: Vec<(String, u64)> = {
            let j = self.junk.lock();
            j.1.iter().filter(|i| i.kind == junk::Kind::Worktree).map(|i| (i.path.clone(), i.size)).collect()
        };
        agents::find(&self.engine.tree.read(), &self.home, &trees)
    }

    /// Рост за последние `days` дней: время точки сравнения и папки.
    pub fn growth(&self, days: i64, min: u64) -> (i64, Vec<Growth>) {
        let base = self.history.lock().dirs_at(now() - days * DAY).ok().flatten();
        match base {
            Some((ts, dirs)) => {
                let t = self.engine.tree.read();
                (ts, grow::compare(&t, &dirs, &self.home, min, &[]))
            }
            None => (0, vec![]),
        }
    }

    /// Что выросло и что уменьшилось с точки сравнения.
    pub fn changes(&self, days: i64) -> Changes {
        const MIN: u64 = 100_000_000;
        let base = self.history.lock().dirs_at(now() - days * DAY).ok().flatten();
        // Точка, снятая пару часов назад, ещё не сравнение.
        let Some((since, dirs)) = base.filter(|b| now() - b.0 > 20 * 3600) else { return Changes::default() };
        let used = self.history.lock().series("disk", since - 3600, 5000).unwrap_or_default();
        let t = self.engine.tree.read();
        Changes {
            since,
            before: used.iter().min_by_key(|p| (p.ts - since).abs()).map(|p| p.value),
            now: self.disk().used,
            grown: grow::compare(&t, &dirs, &self.home, MIN, &[]),
            shrunk: grow::shrunk(&t, &dirs, &self.home, MIN),
        }
    }

    pub fn folder_size(&self, path: &str) -> Option<u64> {
        let t = self.engine.tree.read();
        t.find(path).map(|i| t.nodes[i as usize].size)
    }

    fn sample(&self) {
        let ts = now();
        let disk = self.disk();
        let sizes: Vec<(String, Option<u64>)> = {
            let f = self.history.lock().folders().unwrap_or_default();
            let agents = self.agents().into_iter().map(|a| (format!("agent:{}", a.id), Some(a.size)));
            f.into_iter().map(|p| { let s = self.folder_size(&p); (p, s) }).chain(agents).collect()
        };
        let h = self.history.lock();
        if disk.total > 0 {
            let _ = h.record("disk", ts, disk.used);
        }
        for (p, s) in sizes {
            if let Some(s) = s {
                let _ = h.record(&p, ts, s);
            }
        }
    }

    fn remember_dirs(&self) {
        let ts = now();
        let last = self.history.lock().last_dirs().ok().flatten().unwrap_or(0);
        if ts - last < DIRS_EVERY {
            return;
        }
        // Размеры собираем до блокировки истории: big_dirs сам её читает.
        let dirs = self.big_dirs();
        let _ = self.history.lock().record_dirs(ts, &dirs);
    }

    fn big_dirs(&self) -> Dirs {
        let also: Vec<String> = self.quiet().into_iter().map(|q| q.path).collect();
        grow::snapshot(&self.engine.tree.read(), &also)
    }

    /// С чем сравнивать рост по общему правилу.
    fn baseline(&self, rule: &Rule, ts: i64) -> Option<(i64, Dirs)> {
        if rule.hours > 1 {
            return self.history.lock().dirs_at(ts - rule.hours * 3600).ok().flatten();
        }
        let mut r = self.recent.lock();
        while r.front().is_some_and(|x| x.0 < ts - 3900) {
            r.pop_front();
        }
        let base = r.front().cloned();
        r.push_back((ts, self.big_dirs()));
        base
    }

    /// Ищет резкий рост и сообщает о каждом случае один раз.
    fn warn(&self, app: &AppHandle) {
        let ts = now();
        let rule = self.rule();
        let rules = self.folder_rules();
        let mut quiet: Vec<String> = self.quiet().into_iter().map(|q| q.path).collect();
        let hushed = |p: &str| quiet.iter().any(|q| p == q || p.starts_with(&format!("{q}/")));
        let folders: Vec<String> = self.history.lock().folders().unwrap_or_default();
        // Период нужен, чтобы не повторяться раньше времени.
        let mut found: Vec<(i64, Growth, Rule)> = Vec::new();
        for p in folders {
            let r = match rules.get(&p) {
                Some(FolderRule::Off) => continue,
                Some(FolderRule::Own(r)) => r.clone().tidy(),
                None => rule.clone(),
            };
            if hushed(&p) {
                continue;
            }
            let first = self.history.lock().series(&p, ts - r.hours * 3600, 1000).ok();
            let (Some(first), Some(size)) = (first.and_then(|s| s.first().cloned()), self.folder_size(&p)) else {
                continue;
            };
            if r.fires(first.value, size) {
                let g = Growth { path: p, before: first.value, now: size, repo: false, causes: vec![] };
                found.push((first.ts, g, r));
            }
        }
        // У папок со своим правилом общее не действует.
        quiet.extend(rules.into_keys());
        if let Some((base, dirs)) = self.baseline(&rule, ts) {
            let t = self.engine.tree.read();
            for g in grow::compare(&t, &dirs, &self.home, rule.least(), &quiet) {
                if rule.fires(g.before, g.now) {
                    // Общее сравнение знает причины роста, поэтому оно полезнее.
                    found.retain(|f| f.1.path != g.path);
                    found.push((base, g, rule.clone()));
                }
            }
        }
        for a in self.agents() {
            let key = format!("agent:{}", a.id);
            let hushed = quiet.iter().any(|q| a.path == *q || a.path.starts_with(&format!("{q}/")));
            // Если уже названа папка внутри агента, повторять то же про него целиком незачем.
            if hushed || found.iter().any(|f| f.1.path.starts_with(&a.path) || a.path == f.1.path) {
                continue;
            }
            let first = self.history.lock().series(&key, ts - rule.hours * 3600, 1000).ok();
            let Some(first) = first.and_then(|s| s.first().cloned()) else { continue };
            if rule.fires(first.value, a.size) {
                let g = Growth { path: a.path, before: first.value, now: a.size, repo: false, causes: vec![] };
                found.push((first.ts, g, rule.clone()));
            }
        }
        let mut any = false;
        for (since, g, rule) in found {
            let h = self.history.lock();
            let step = (g.now - g.before) / 2;
            let told = h.last_alert(&g.path).ok().flatten();
            let pause = (rule.hours * 3600).max(DAY);
            if told.is_some_and(|(at, size)| ts - at < pause && g.now < size + step.max(rule.least())) {
                continue;
            }
            let json = serde_json::json!({ "since": since, "growth": g }).to_string();
            let _ = h.add_alert(ts, &g.path, g.before, g.now, &json);
            drop(h);
            any = true;
            if self.setting("notify", "1") == "1" {
                let (title, body) = growth_text(&g, ts - since);
                notify::show(&format!("grow:{}", g.path), &title, &body);
            }
        }
        if any {
            let _ = app.emit("alerts", ());
        }
        let d = self.disk();
        let said: i64 = self.setting("low_said", "0").parse().unwrap_or(0);
        let then: u64 = self.setting("low_free", "0").parse().unwrap_or(0);
        if said > 0 && d.free > self.low_limit(d.total) / 5 * 6 {
            // Место снова есть: о следующей нехватке скажем сразу, не дожидаясь завтра.
            let _ = self.history.lock().set("low_said", "0");
        }
        // Раз в сутки, а если место тает на глазах, то и раньше.
        if self.is_low(&d) && (ts - said > DAY || d.free < then / 2) && self.setting("notify", "1") == "1" {
            let h = self.history.lock();
            let _ = h.set("low_said", &ts.to_string());
            let _ = h.set("low_free", &d.free.to_string());
            drop(h);
            let junk = self.reclaim.load(Acquire);
            let title = i18n::t("notify.low_title", &[]);
            let body = i18n::t(
                if junk > 0 { "notify.low_body" } else { "notify.low_none" },
                &[("free", &i18n::size(d.free)), ("junk", &i18n::size(junk))],
            );
            notify::show("low", &title, &body);
        }
    }
}

/// Сумма отмеченного без двойного счёта вложенных папок.
fn total(v: &[Item]) -> u64 {
    let safe: Vec<&Item> = v.iter().filter(|i| i.picked && i.level == Level::Safe).collect();
    let paths: HashSet<&str> = safe.iter().map(|i| i.path.as_str()).collect();
    safe.iter()
        .filter(|i| {
            let mut p = i.path.as_str();
            while let Some(c) = p.rfind('/') {
                p = &p[..c];
                if paths.contains(p) {
                    return false;
                }
            }
            true
        })
        .map(|i| i.size)
        .sum()
}

pub fn growth_text(g: &Growth, secs: i64) -> (String, String) {
    let name = g.path.rsplit('/').next().unwrap_or(&g.path);
    let hours = (secs / 3600).max(1);
    let period = if (20..=30).contains(&hours) {
        i18n::t("period.day", &[])
    } else {
        i18n::t("period.hours", &[("n", &hours.to_string())])
    };
    let title = i18n::t("notify.grow_title", &[("name", name)]);
    let mut body = i18n::t(
        "notify.grow_body",
        &[("before", &i18n::size(g.before)), ("now", &i18n::size(g.now)), ("period", &period)],
    );
    if let Some(c) = g.causes.first() {
        let mut what = c.name.clone();
        if let Some(k) = c.kind {
            what = format!("{what} ({})", i18n::t(&format!("kind.{k}"), &[]));
        }
        body.push(' ');
        body.push_str(&i18n::t("notify.cause", &[("what", &what), ("size", &i18n::size(c.size))]));
    }
    (title, body)
}

/// Полный скан с показом хода работы.
pub fn rescan(app: &AppHandle, s: &Shared) {
    if s.engine.scanning.load(Acquire) {
        return;
    }
    let (a, w) = (app.clone(), s.clone());
    // Полная скорость, только если результат ждут: окно открыто или показывать пока нечего.
    let front = !s.engine.ready() || app.get_webview_window("main").is_some_and(|w| w.is_visible().unwrap_or(false));
    let _hurry = front.then(sys::Hurry::new);
    let live = Arc::new(AtomicBool::new(true));
    let on = live.clone();
    // Даже если скан оборвётся внутренней ошибкой, окно не останется с бегущим счётчиком.
    struct Over(AppHandle, Arc<AtomicBool>);
    impl Drop for Over {
        fn drop(&mut self) {
            self.1.store(false, Release);
            let _ = self.0.emit("scan", false);
            let _ = self.0.emit("changed", ());
        }
    }
    std::thread::spawn(move || {
        while on.load(Acquire) {
            let p = w.engine.progress.read().clone();
            let _ = a.emit("progress", (p.files.load(Relaxed), p.bytes.load(Relaxed)));
            std::thread::sleep(Duration::from_millis(150));
        }
    });
    let _ = app.emit("scan", true);
    let _over = Over(app.clone(), live);
    s.engine.full_scan();
    unsafe { libmimalloc_sys::mi_collect(true) };
}

/// Внутренняя ошибка не должна останавливать фоновую работу: её причина уже в журнале ошибок, продолжаем.
fn hold(f: impl FnOnce()) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
}

pub fn run(app: AppHandle, s: Shared) {
    sys::yield_disk(true);
    hold(|| begin(&app, &s));
    watch(app, s);
}

fn begin(app: &AppHandle, s: &Shared) {
    let full = s.full_access.load(Acquire);
    let same = s.setting("full_access", "") == (full as u8).to_string();
    if !same {
        // Набор видимых папок другой: старые размеры сравнивать не с чем.
        let h = s.history.lock();
        let _ = h.forget_dirs();
        let _ = h.set("full_access", &(full as u8).to_string());
    }
    s.sample();
    tray::update(app, s);
    let kept = if same { s.engine.restore() } else { Kept::No };
    if kept == Kept::Old {
        // Прежняя карта видна сразу, а свежая заменит её, когда будет готова.
        let _ = app.emit("changed", ());
    }
    if kept != Kept::Good {
        rescan(app, s);
    }
    let _ = app.emit("changed", ());
    let (a, w) = (app.clone(), s.clone());
    std::thread::spawn(move || update::look(&a, &w, true));
}

fn watch(app: AppHandle, s: Shared) {
    let mut seen = Instant::now();
    let mut checked = Instant::now();
    let mut heard = Instant::now();
    let mut samples = 0u32;
    loop {
        hold(|| {
        let window = app.get_webview_window("main").filter(|w| w.is_visible().unwrap_or(false));
        let helper = app.get_webview_window("helper").is_some();
        // Диск читаем, только когда на результат кто-то смотрит. Без окна изменения копятся в памяти
        // до очередного замера, и папка, которая менялась сто раз, читается один раз.
        let every = window.as_ref().map(|w| if w.is_focused().unwrap_or(false) { 3 } else { 30 });
        if every.is_some_and(|n| seen.elapsed() >= Duration::from_secs(n)) {
            seen = Instant::now();
            if !s.cleaning.load(Acquire) && s.engine.catch_up(1800) > 0 {
                let _ = app.emit("changed", ());
            }
        } else if heard.elapsed() >= Duration::from_secs(20) {
            heard = Instant::now();
            s.engine.collect();
        }
        if !s.full_access.load(Acquire) && checked.elapsed() > Duration::from_secs(5) && (window.is_some() || helper) {
            checked = Instant::now();
            if access::full(&s.home) {
                s.full_access.store(true, Release);
                access::widen(&app, &s);
            }
        }
        if s.engine.ready() && now() - s.sampled.load(Acquire) >= sample_every() {
            s.sampled.store(now(), Release);
            if !s.cleaning.load(Acquire) {
                s.engine.catch_up(6 * 3600);
            }
            // Поиск мусора спрашивает git о каждом worktree, поэтому в фоне он идёт раз в час.
            if samples % 6 == 0 {
                s.find_junk(0);
                tidy::run(&app, &s);
                update::look(&app, &s, false);
            }
            samples += 1;
            s.sample();
            s.warn(&app);
            s.remember_dirs();
            let _ = s.engine.save_if_older(DAY);
            tray::update(&app, &s);
        }
        });
        std::thread::sleep(Duration::from_secs(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Не прочитался список защищённых папок: удалять нельзя ничего, а не «всё, что не защищено по умолчанию».
    #[test]
    fn unreadable_shield_stops_removal() {
        let d = std::env::temp_dir().join(format!("cull-shield-{}", std::process::id()));
        let s = App::new(d.clone()).unwrap();
        assert!(s.guard().is_ok() && s.shield() == Ok(Shield::default()));
        s.store("shield", &Shield { own: vec!["/x/mine".into()], ..Default::default() }).unwrap();
        assert_eq!(s.shield().unwrap().own, ["/x/mine"]);
        s.history.lock().set("shield", "{\"keys\":tr").unwrap();
        assert_eq!(s.guard().err().unwrap().code, "shield.lost");
        let path = format!("{}/cache", s.home);
        let item: Item = Item {
            path, title: "cache".into(), kind: junk::Kind::AppCache, size: 1, mtime: 0, level: Level::Safe, what: "what.app_cache".into(), why: vec![],
            branch: None, picked: true, done: false, young: false, busy: None, ino: 0,
        };
        *s.junk.lock() = (s.engine.epoch.load(Acquire), vec![item], now());
        let v = s.find_junk(60);
        assert!(v[0].level == Level::Blocked && !v[0].picked && s.reclaim.load(Acquire) == 0);
        std::fs::remove_dir_all(d).unwrap();
    }

    /// Выход ждёт конца начатого удаления, а новое после этого не начинается.
    #[test]
    fn leaving_waits_for_the_current_item() {
        let d = std::env::temp_dir().join(format!("cull-leave-{}", std::process::id()));
        let s = App::new(d.clone()).unwrap();
        let hand = s.hand(true, true).unwrap();
        assert!(s.hand(true, true).is_err() && s.hand(false, true).is_ok());
        std::thread::scope(|t| {
            let since = Instant::now();
            let out = t.spawn(|| s.leave());
            std::thread::sleep(Duration::from_millis(300));
            assert!(s.leaving.load(Acquire));
            drop(hand);
            out.join().unwrap();
            assert!((0.3..5.0).contains(&since.elapsed().as_secs_f64()));
        });
        assert!(s.hand(false, false).is_err() && !s.cleaning.load(Acquire));
        std::fs::remove_dir_all(d).unwrap();
    }
}
