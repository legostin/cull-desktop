//! Поиск мусора по готовому дереву: без повторного чтения диска, за миллисекунды.
use crate::kind;
use crate::git;
use crate::msg::Msg;
use crate::tree::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    AppCache,
    DevCache,
    Xcode,
    Artifact,
    Worktree,
    Logs,
    Download,
    Backup,
    Trash,
    BigFile,
    AgentHistory,
    Docker,
    Simulator,
    Model,
    Capture,
    Dump,
    Vm,
}

impl Item {
    /// Живёт не одной папкой, а внутри чужой программы: Корзины для него нет.
    pub fn direct(&self) -> bool {
        !self.path.starts_with('/')
    }
    /// Отдельный файл журнала, а не папка журналов программы.
    pub fn log_file(&self) -> bool {
        self.kind == Kind::Logs && self.what.code == "what.log_file"
    }
}



#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Восстановится само или сборкой.
    Safe,
    /// Решать человеку.
    Review,
    /// Удалить нельзя.
    Blocked,
}

#[derive(Clone, Debug, Serialize)]
pub struct Item {
    pub path: String,
    pub title: String,
    pub kind: Kind,
    pub size: u64,
    pub mtime: u32,
    pub level: Level,
    /// Что это такое.
    pub what: Msg,
    /// Почему можно удалить и чем это грозит.
    pub why: Vec<Msg>,
    /// Ветка рабочего дерева.
    pub branch: Option<String>,
    /// Отмечен сразу.
    pub picked: bool,
    /// Worktree, работа в котором закончена: влита и давно не менялась.
    pub done: bool,
    /// Свежее, чем просил человек: в списке скрыто.
    pub young: bool,
    /// Программа, которая сейчас этим пользуется: сначала её надо закрыть.
    pub busy: Option<String>,
    #[serde(skip)]
    pub ino: u64,
}

const DAY: i64 = 86_400;
pub const MIN: u64 = 5 * BIG;

struct Fixed {
    path: &'static str,
    kind: Kind,
    /// Показать каждый вложенный элемент отдельно.
    each: bool,
    level: Level,
    title: &'static str,
    why: &'static str,
}

const fn f(
    path: &'static str,
    kind: Kind,
    each: bool,
    level: Level,
    title: &'static str,
    why: &'static str,
) -> Fixed {
    Fixed { path, kind, each, level, title, why }
}

use Kind::*;
use Level::*;
const FIXED: &[Fixed] = &[
    f("Library/Caches", AppCache, true, Safe, "", "why.app_cache"),
    f(".npm/_cacache", DevCache, false, Safe, "npm", "why.redownload"),
    f(".npm/_npx", DevCache, false, Safe, "npx", "why.redownload"),
    f(".yarn/berry/cache", DevCache, false, Safe, "Yarn", "why.redownload"),
    f(".bun/install/cache", DevCache, false, Safe, "Bun", "why.redownload"),
    f("Library/pnpm/store", DevCache, false, Review, "pnpm store", "why.shared_store"),
    f(".cargo/registry/cache", DevCache, false, Safe, "Cargo registry/cache", "why.redownload"),
    f(".cargo/registry/src", DevCache, false, Safe, "Cargo registry/src", "why.redownload"),
    f(".cargo/git/checkouts", DevCache, false, Safe, "Cargo: git", "why.redownload"),
    f(".gradle/caches", DevCache, false, Safe, "Gradle", "why.redownload"),
    f(".m2/repository", DevCache, false, Review, "Maven", "why.local_packages"),
    f("go/pkg/mod", DevCache, false, Safe, "Go modules", "why.redownload"),
    f(".cocoapods/repos", DevCache, false, Safe, "CocoaPods", "why.redownload"),
    f(".pub-cache/hosted", DevCache, false, Safe, "Dart, Flutter", "why.redownload"),
    f(".cache", DevCache, true, Review, "", "why.big_download"),
    f(".cache/huggingface", DevCache, true, Review, "", "why.big_download"),
    f("Library/Developer/Xcode/DerivedData", Xcode, true, Safe, "", "why.rebuild"),
    f("Library/Developer/Xcode/iOS DeviceSupport", Xcode, true, Safe, "", "why.device"),
    f("Library/Developer/Xcode/watchOS DeviceSupport", Xcode, true, Safe, "", "why.device"),
    f("Library/Developer/CoreSimulator/Caches", Xcode, false, Safe, "CoreSimulator", "why.app_cache"),
    f("Library/Developer/Xcode/Archives", Xcode, true, Review, "", "why.archives"),
    f("Library/Logs", Logs, true, Safe, "", "why.logs"),
    f("Library/Application Support/MobileSync/Backup", Backup, true, Review, "", "why.backup"),
    f(".Trash", Trash, true, Review, "", "why.trash"),
];

/// Что это такое, простыми словами.
fn about(path: &str, title: &str) -> Msg {
    let named = |code| Msg::new(code).with("name", title);
    match path {
        "Library/Caches" => named("what.app_cache"),
        ".npm/_npx" => "what.npx".into(),
        "Library/pnpm/store" => "what.store".into(),
        ".m2/repository" => "what.maven".into(),
        ".cache" | ".cache/huggingface" => named("what.tool"),
        "Library/Developer/Xcode/DerivedData" => {
            // Xcode дописывает к имени проекта случайный хвост.
            Msg::new("what.derived").with("name", title.rsplit_once('-').map_or(title, |x| x.0))
        }
        "Library/Developer/Xcode/iOS DeviceSupport" | "Library/Developer/Xcode/watchOS DeviceSupport" => {
            named("what.device")
        }
        "Library/Developer/CoreSimulator/Caches" => "what.simulator".into(),
        "Library/Developer/Xcode/Archives" => "what.archive".into(),
        "Library/Logs" => named("what.logs"),
        "Library/Application Support/MobileSync/Backup" => "what.backup".into(),
        ".Trash" => "what.trash".into(),
        _ => named("what.packages"),
    }
}

/// То же для результатов сборки и зависимостей проекта.
fn about_artifact(name: &str, project: &str) -> Msg {
    let code = match name {
        "node_modules" => "what.node_modules",
        "Pods" => "what.pods",
        "target" | ".next" | ".nuxt" | ".turbo" | ".parcel-cache" | ".svelte-kit" | "build" | ".gradle" => "what.build",
        _ => "what.venv",
    };
    Msg::new(code).with("name", project)
}

/// Чем папка похожа на результат сборки. Пустая строка — не похожа.
fn artifact(name: &str, own: u16, parent: u16) -> &'static str {
    match name {
        "node_modules" if parent & F_PKGJSON != 0 => "why.reinstall",
        "target" if parent & F_CARGO != 0 => "why.rebuild",
        ".next" | ".nuxt" | ".turbo" | ".parcel-cache" | ".svelte-kit" if parent & F_PKGJSON != 0 => {
            "why.rebuild"
        }
        "Pods" if parent & F_PODFILE != 0 => "why.reinstall",
        "build" | ".gradle" if parent & F_GRADLE != 0 => "why.rebuild",
        _ if own & F_PYVENV != 0 => "why.reinstall",
        _ => "",
    }
}

/// Модели Hugging Face и LM Studio, каждая отдельно. Модели Ollama делят файлы между собой, поэтому они в `ollama.rs`.
fn models(t: &Tree, home: &str, put: &mut impl FnMut(u32, String, &'static str, &'static str)) {
    let big = |i: &u32| t.nodes[*i as usize].size >= MIN && t.nodes[*i as usize].is_dir();
    if let Some(hub) = t.find(&format!("{home}/.cache/huggingface/hub")) {
        for i in t.children(hub).filter(big) {
            // «models--org--name», внутри имени тоже бывают дефисы.
            if let Some((kind, name)) = t.name(i).split_once("--") {
                let set = kind == "datasets";
                put(i, name.replacen("--", "/", 1), if set { "what.dataset" } else { "what.model" }, "why.model");
            }
        }
    }
    for root in [".lmstudio/models", ".cache/lm-studio/models"] {
        let Some(root) = t.find(&format!("{home}/{root}")) else { continue };
        for org in t.children(root).filter(big) {
            for i in t.children(org).filter(big) {
                put(i, format!("{}/{}", t.name(org), t.name(i)), "what.model", "why.model");
            }
        }
    }
}

/// Виртуальные машины: только показываем, удалять их надо в самой программе.
fn machines(t: &Tree, home: &str, put: &mut impl FnMut(u32, String, &'static str)) {
    let big = |i: &u32| t.nodes[*i as usize].size >= MIN;
    // Папка, расширение машины и программа.
    for (dir, ext, app) in [
        ("Parallels", ".pvm", "Parallels"),
        ("Virtual Machines.localized", ".vmwarevm", "VMware Fusion"),
        ("Library/Containers/com.utmapp.UTM/Data/Documents", ".utm", "UTM"),
        ("VirtualBox VMs", "", "VirtualBox"),
        (".tart/vms", "", "Tart"),
        (".lima", "", "Lima"),
    ] {
        let Some(d) = t.find(&format!("{home}/{dir}")) else { continue };
        for i in t.children(d).filter(big) {
            let name = t.name(i);
            if t.nodes[i as usize].is_dir() && !name.starts_with('_') && let Some(name) = name.strip_suffix(ext) {
                put(i, format!("{name}, {app}"), "what.vm");
            }
        }
    }
    // Здесь один диск на все контейнеры и машины, по отдельности их снаружи не видно.
    for (dir, app) in [("Library/Group Containers/HUAQ24HBR6.dev.orbstack", "OrbStack"), ("Library/Containers/com.docker.docker", "Docker Desktop"), (".colima", "Colima")] {
        if let Some(i) = t.find(&format!("{home}/{dir}")).filter(big) {
            put(i, app.into(), "what.vm_all");
        }
    }
}

/// Файл журнала по имени: server.log, server.log.1, server.log.gz.
pub fn is_log(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    let Some((stem, _)) = low.strip_suffix(".log").map(|s| (s, "")).or_else(|| low.split_once(".log.")) else { return false };
    // У баз данных и очередей (LevelDB, Kafka) имена из одних цифр: это не журнал, а сами данные.
    stem.bytes().any(|b| b.is_ascii_alphabetic())
        // server.log.db и подобное тоже данные.
        && !matches!(kind::FILE_KINDS[kind::of(&low) as usize], "database" | "code" | "document")
}

/// Выгрузка базы данных: site.sql, site.sql.gz, backup.dump. Рабочий файл Redis (dump.rdb) сюда не входит.
pub fn is_dump(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    let bare = [".gz", ".zst", ".xz", ".bz2", ".lz4", ".zip"].iter().find_map(|e| low.strip_suffix(e)).unwrap_or(&low);
    [".sql", ".dump", ".pgdump", ".mysqldump"].iter().any(|e| bare.ends_with(e))
}

/// Крупные журналы и выгрузки баз в проектах и папках программ: всё, что лежит вне уже найденного.
fn loose_files(t: &Tree, home: &str, found: &[Item]) -> Vec<(u32, Kind)> {
    let known: std::collections::HashSet<&str> = found.iter().map(|i| i.path.as_str()).collect();
    let skip: Vec<u32> = ["Library/Logs", "Library/Caches", ".Trash"].iter().filter_map(|p| t.find(&format!("{home}/{p}"))).collect();
    let mut stack: Vec<u32> = t.find(home).into_iter().collect();
    let mut out = Vec::new();
    while let Some(i) = stack.pop() {
        for c in t.children(i) {
            let (n, name) = (&t.nodes[c as usize], t.name(c));
            if n.size < MIN || skip.contains(&c) {
                continue;
            }
            if !n.is_dir() {
                if known.contains(t.path(c).as_str()) {
                    continue;
                }
                if is_log(name) {
                    out.push((c, Logs));
                } else if is_dump(name) && !t.path(c)[home.len()..].starts_with("/Library/") {
                    out.push((c, Dump));
                }
            } else if name != ".git" && !name.ends_with(".app") && !name.ends_with("library") && !known.contains(t.path(c).as_str()) {
                stack.push(c);
            }
        }
    }
    out
}

/// Быстрая часть: только дерево, без обращений к диску и git.
pub fn find(t: &Tree, home: &str, now: i64) -> Vec<Item> {
    let mut out = Vec::new();
    let Some(home_id) = t.find(home) else { return out };
    let old = |mtime: u32, days: i64| now - mtime as i64 > days * DAY;
    let item = |id: u32, title: String, kind, level, what: Msg, why: Vec<Msg>, picked| {
        let n = &t.nodes[id as usize];
        Item { path: t.path(id), title, kind, size: n.size, mtime: n.mtime, level, what, why, branch: None, picked, done: false, young: false, busy: None, ino: n.ino }
    };
    for r in FIXED {
        let Some(id) = t.find(&format!("{home}/{}", r.path)) else { continue };
        let ids: Vec<u32> = if r.each { t.children(id).collect() } else { vec![id] };
        for i in ids {
            let n = &t.nodes[i as usize];
            let name = t.name(i);
            // Кеши самой системы macOS защищает и обслуживает сама.
            if n.size < MIN || n.has(F_DENIED) || (r.kind == AppCache && name.starts_with("com.apple."))
                // Модели показываем по одной, ниже.
                || (r.path == ".cache" && matches!(name, "huggingface" | "lm-studio")) || (r.path == ".cache/huggingface" && name == "hub") {
                continue;
            }
            let title = if r.each { name.to_string() } else { r.title.to_string() };
            let what = about(r.path, &title);
            out.push(item(i, title, r.kind, r.level, what, vec![r.why.into()], r.level == Safe));
        }
    }
    if let Some(d) = t.find(&format!("{home}/Downloads")) {
        for i in t.children(d) {
            let (n, name) = (&t.nodes[i as usize], t.name(i));
            let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
            if n.size >= MIN
                && old(n.mtime, 30)
                && matches!(ext.as_str(), "dmg" | "pkg" | "iso" | "zip" | "xip" | "gz" | "rar" | "7z")
            {
                out.push(item(i, name.into(), Download, Review, "what.installer".into(), vec!["why.installer".into()], false));
            }
        }
    }
    // История сессий: это данные человека, поэтому только давно забытая и никогда не отмечена.
    for p in crate::agents::projects(t, home) {
        if let Some(id) = t.find(&p.path).filter(|_| p.size >= MIN && old(p.mtime, 30)) {
            let what = Msg::new("what.agent_history").with("name", &p.name);
            out.push(item(id, p.name, AgentHistory, Review, what, vec!["why.agent_history".into()], false));
        }
    }
    // Проекты: обход дома с отсечением уже найденного.
    // Второе поле — внутри рабочего дерева git, третье — последняя работа над проектом.
    let mut stack: Vec<(u32, bool)> = Vec::new();
    for i in t.children(home_id) {
        let name = t.name(i);
        if t.nodes[i as usize].is_dir() && !matches!(name, "Library" | "Applications" | ".Trash") {
            stack.push((i, !name.starts_with('.')));
        }
    }
    while let Some((i, project)) = stack.pop() {
        let n = &t.nodes[i as usize];
        let worktree = n.has(F_GITFILE);
        let project = project || worktree;
        if worktree && n.size >= MIN {
            out.push(item(i, t.name(i).into(), Worktree, Review, "what.worktree".into(), vec![], false));
        }
        for c in t.children(i) {
            let k = &t.nodes[c as usize];
            let name = t.name(c);
            if !k.is_dir() || k.size < MIN || name == ".git" || name.ends_with(".app") {
                continue;
            }
            let why = if project { artifact(name, k.flags, n.flags) } else { "" };
            if why.is_empty() {
                stack.push((c, project));
                continue;
            }
            let used = activity(t, i, c);
            let idle = old(used, 14);
            let mut it = item(c, format!("{}/{name}", t.name(i)), Artifact, if idle { Safe } else { Review }, about_artifact(name, t.name(i)), vec![why.into()], idle);
            it.mtime = used;
            if !idle {
                it.why.insert(0, "why.active".into());
            }
            out.push(it);
        }
    }
    models(t, home, &mut |i, title, code, why| out.push(item(i, title.clone(), Model, Review, Msg::new(code).with("name", title), vec![why.into()], false)));
    machines(t, home, &mut |i, title, code| out.push(item(i, title.clone(), Vm, Blocked, Msg::new(code).with("name", title), vec!["why.vm".into()], false)));
    for (i, kind) in loose_files(t, home, &out) {
        let parent = t.name(t.nodes[i as usize].parent);
        let title = t.name(i).to_string();
        let (what, why) = if kind == Dump { ("what.dump", "why.dump") } else { ("what.log_file", "why.log_file") };
        out.push(item(i, title, kind, Review, Msg::new(what).with("name", parent), vec![why.into()], false));
    }
    out.sort_by_key(|i| std::cmp::Reverse(i.size));
    out
}

/// Когда над проектом работали: всё, кроме самих результатов сборки.
fn activity(t: &Tree, project: u32, artifact_id: u32) -> u32 {
    t.children(project)
        .filter(|&c| c != artifact_id && !git::rebuildable(t.name(c)))
        .map(|c| t.nodes[c as usize].mtime)
        .max()
        .unwrap_or(t.nodes[project as usize].mtime)
}

/// Ветку могли влить без единого изменения в самой папке, поэтому ответ со временем устаревает.
const FRESH: i64 = 6 * 3600;

/// Ответы git помним, пока рабочее дерево не изменилось.
#[derive(Default)]
pub struct GitCache(Mutex<HashMap<String, (u32, u64, Option<git::Worktree>, i64)>>);

/// Медленная часть: спрашивает git про каждое рабочее дерево, параллельно.
pub fn judge_worktrees(items: &mut Vec<Item>, cache: &GitCache, now: i64) {
    let todo: Vec<(String, u32, u64)> = items
        .iter()
        .filter(|i| i.kind == Worktree)
        .map(|i| (i.path.clone(), i.mtime, i.size))
        .collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..todo.len().min(8) {
            s.spawn(|| {
                while let Some((p, m, z)) =
                    todo.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    let hit = cache.0.lock().unwrap().get(p).is_some_and(|c| (c.0, c.1) == (*m, *z) && now - c.3 < FRESH);
                    if !hit {
                        let w = git::worktree_admin(p).map(|_| git::inspect(p));
                        cache.0.lock().unwrap().insert(p.clone(), (*m, *z, w, now));
                    }
                }
            });
        }
    });
    let c = cache.0.lock().unwrap();
    items.retain_mut(|i| {
        if i.kind != Worktree {
            return true;
        }
        // Подмодули тоже держат .git файлом, но это не worktree.
        let Some((_, _, Some(w), _)) = c.get(&i.path) else { return false };
        i.why = w.describe();
        i.branch = w.branch.clone();
        i.level = if w.locked {
            Blocked
        } else if w.clean() && now - i.mtime as i64 > 3 * DAY {
            Safe
        } else {
            Review
        };
        i.done = i.level == Safe && w.done();
        if let Some(m) = w.main_repo.as_deref().and_then(|m| m.rsplit('/').next()) {
            if m != i.title {
                i.title = format!("{m} → {}", i.title);
            }
        }
        true
    });
}

/// Крупные файлы, которые давно не менялись. Только подсказка, сами не отмечаются.
pub fn big_files(t: &Tree, home: &str, now: i64, min: u64, days: i64) -> Vec<Item> {
    let Some(h) = t.find(home) else { return vec![] };
    let mut stack = vec![h];
    let mut v = Vec::new();
    while let Some(i) = stack.pop() {
        for c in t.children(i) {
            let n = &t.nodes[c as usize];
            if n.size < min {
                continue;
            }
            if n.is_dir() {
                stack.push(c);
            } else if now - n.mtime as i64 > days * DAY && !is_log(t.name(c)) && !is_dump(t.name(c)) {
                v.push(c);
            }
        }
    }
    v.sort_by_key(|&c| std::cmp::Reverse(t.nodes[c as usize].size));
    v.truncate(200);
    v.into_iter()
        .map(|c| {
            let n = &t.nodes[c as usize];
            Item {
                path: t.path(c),
                title: t.name(c).into(),
                kind: BigFile,
                size: n.size,
                mtime: n.mtime,
                level: Review,
                what: "what.big_file".into(),
                why: vec!["why.big_file".into()],
                branch: None,
                picked: false,
                done: false,
                young: false,
                busy: None,
                ino: n.ino,
            }
        })
        .collect()
}
