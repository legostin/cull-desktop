//! Проверка git worktrees: что пропадёт, если удалить каталог.
use crate::msg::Msg;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct Worktree {
    pub branch: Option<String>,
    pub main_repo: Option<String>,
    /// Основного репозитория больше нет.
    pub orphan: bool,
    pub locked: bool,
    /// Незакоммиченные и неотслеживаемые файлы.
    pub dirty: usize,
    /// Игнорируемые файлы, которые нельзя восстановить сборкой, например .env.
    pub ignored: Vec<String>,
    /// Коммиты, до которых не ведёт ни одна ветка.
    pub detached_work: bool,
    pub error: Option<String>,
    /// Ветка, в которую всё уже влито.
    pub merged: Option<String>,
    /// Коммиты, которых нет ни на сервере, ни в основной ветке.
    pub unpushed: usize,
    /// Отложенные изменения (stash), сделанные на этой ветке.
    pub stashes: usize,
}

impl Worktree {
    pub fn clean(&self) -> bool {
        !self.orphan
            && !self.locked
            && self.dirty == 0
            && self.ignored.is_empty()
            && !self.detached_work
            && self.error.is_none()
    }

    /// Работа закончена: всё закоммичено, влито и ничего не отложено.
    pub fn done(&self) -> bool {
        self.clean() && self.merged.is_some() && self.stashes == 0
    }

    /// Замечания по порядку важности. Пусто не бывает: чистое дерево так и называется.
    pub fn describe(&self) -> Vec<Msg> {
        if self.orphan {
            return vec!["wt.orphan".into()];
        }
        if let Some(e) = &self.error {
            return vec![Msg::new("wt.error").with("text", e)];
        }
        let mut v = Vec::new();
        if self.locked {
            v.push("wt.locked".into());
        }
        if self.dirty > 0 {
            v.push(Msg::new("wt.dirty").with("n", self.dirty));
        }
        if self.detached_work {
            v.push("wt.detached".into());
        }
        if !self.ignored.is_empty() {
            let list = self.ignored.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
            let n = self.ignored.len();
            v.push(if n > 3 {
                Msg::new("wt.ignored_more").with("list", list).with("n", n - 3)
            } else {
                Msg::new("wt.ignored").with("list", list)
            });
        }
        if v.is_empty() {
            v.push("wt.clean".into());
            match &self.merged {
                Some(b) => v.push(Msg::new("wt.merged").with("branch", b)),
                None => v.push("wt.unmerged".into()),
            }
        }
        if self.merged.is_none() && self.unpushed > 0 {
            v.push(Msg::new("wt.unpushed").with("n", self.unpushed));
        }
        if self.stashes > 0 {
            v.push(Msg::new("wt.stash").with("n", self.stashes));
        }
        v
    }
}

/// Запускает git без побочных действий: без блокировок, хуков fsmonitor и запросов пароля.
pub fn git(dir: &str, args: &[&str]) -> Result<String, String> {
    git_with(dir, args, &[])
}

fn git_with(dir: &str, args: &[&str], env: &[(&str, &str)]) -> Result<String, String> {
    let mut child = Command::new("/usr/bin/git")
        .args(["--no-optional-locks", "-c", "core.fsmonitor=false", "-C", dir])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .envs(env.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let read = |mut r: Box<dyn std::io::Read + Send>| {
        std::thread::spawn(move || {
            let mut s = Vec::new();
            let _ = r.read_to_end(&mut s);
            String::from_utf8_lossy(&s).into_owned()
        })
    };
    let out = read(Box::new(child.stdout.take().unwrap()));
    let err = read(Box::new(child.stderr.take().unwrap()));
    let start = Instant::now();
    let status = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(s) => break s,
            None if start.elapsed() > Duration::from_secs(20) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("timeout".into());
            }
            None => std::thread::sleep(Duration::from_millis(3)),
        }
    };
    let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    if status.success() {
        Ok(out)
    } else {
        Err(err.lines().next().unwrap_or("git").to_string())
    }
}

/// Каталог служебных данных, если `.git` — файл именно рабочего дерева, а не подмодуля.
pub fn worktree_admin(path: &str) -> Option<String> {
    let s = std::fs::read_to_string(Path::new(path).join(".git")).ok()?;
    let dir = s.lines().next()?.strip_prefix("gitdir:")?.trim();
    let full = if dir.starts_with('/') { dir.into() } else { format!("{path}/{dir}") };
    let up = Path::new(&full).parent()?;
    (up.file_name()? == "worktrees").then_some(full)
}

/// Каталоги, которые восстанавливаются сборкой или установкой.
pub fn rebuildable(name: &str) -> bool {
    matches!(
        name,
        "node_modules"
            | "target"
            | ".venv"
            | "venv"
            | "Pods"
            | "dist"
            | "build"
            | "out"
            | ".next"
            | ".nuxt"
            | ".turbo"
            | ".gradle"
            | ".cache"
            | ".parcel-cache"
            | ".svelte-kit"
            | "coverage"
            | "DerivedData"
            | ".godot"
            | ".build"
            | ".output"
            | ".sconsign.dblite"
            | "__pycache__"
            | ".pytest_cache"
            | ".mypy_cache"
            | ".ruff_cache"
            | ".DS_Store"
            | "next-env.d.ts"
    ) || name.ends_with(".tsbuildinfo")
        || name.ends_with(".pyc")
        || name.ends_with(".os")
        || name.ends_with(".o")
}

/// Пропажа `a` ничего не отнимет: это ссылка либо такое же лежит в `b`.
/// `budget` ограничивает чтение, чтобы проверка не нагружала диск.
fn has_twin(a: &Path, b: &Path, budget: &mut u64) -> bool {
    let Ok(m) = std::fs::symlink_metadata(a) else { return false };
    if m.is_symlink() {
        return true;
    }
    if m.is_dir() {
        let Ok(list) = std::fs::read_dir(a) else { return false };
        return list.into_iter().all(|e| {
            *budget = budget.saturating_sub(512);
            *budget > 0 && e.is_ok_and(|e| has_twin(&e.path(), &b.join(e.file_name()), budget))
        });
    }
    let same = std::fs::symlink_metadata(b).is_ok_and(|n| n.is_file() && n.len() == m.len());
    if !same || !m.is_file() || m.len() * 2 > *budget {
        return false;
    }
    *budget -= m.len() * 2;
    matches!((std::fs::read(a), std::fs::read(b)), (Ok(x), Ok(y)) if x == y)
}

/// Незакоммиченные файлы и игнорируемые, которых не вернёт сборка. То, что лежит и в `main`, не считаем.
fn leftovers(path: &str, main: Option<&str>) -> Result<(usize, Vec<String>), String> {
    let mut budget = 8_000_000;
    let (mut dirty, mut ignored) = (0, Vec::new());
    let s = git(path, &["status", "--porcelain=v1", "-z", "--ignored=matching", "--untracked-files=normal"])?;
    let mut it = s.split('\0').filter(|r| r.len() > 3);
    while let Some(r) = it.next() {
        let (code, name) = (&r[..2], &r[3..]);
        if code == "!!" {
            let base = name.trim_end_matches('/').rsplit('/').next().unwrap_or(name);
            let mut twin = || main.is_some_and(|m| has_twin(&Path::new(path).join(name), &Path::new(m).join(name), &mut budget));
            if !rebuildable(base) && !twin() {
                ignored.push(name.to_string());
            }
            continue;
        }
        dirty += 1;
        if code.contains('R') || code.contains('C') {
            it.next(); // у переименования вторым полем идёт старое имя
        }
    }
    Ok((dirty, ignored))
}

/// Что исчезнет вместе с репозиторием: чего нет на сервере, судя по последнему обмену с ним.
/// `root` — удаляемая папка: рабочие копии внутри неё уйдут вместе с репозиторием, а снаружи сломаются.
pub fn loss(path: &str, root: &str) -> Vec<Msg> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let unsaved = |files: usize, commits: usize, stashes: usize| {
        Msg::new("err.unsaved").with("name", name).with("files", files).with("commits", commits).with("stashes", stashes)
    };
    let failed = |e: String| vec![Msg::new("wt.error").with("text", e)];
    let dot = Path::new(path).join(".git");
    if dot.is_file() {
        // Подмодуль проверяется вместе со своим репозиторием, а у worktree коммиты остаются в основном.
        if worktree_admin(path).is_none() {
            return vec![];
        }
        let w = inspect(path);
        if let Some(e) = w.error {
            return failed(e);
        }
        if w.orphan {
            return vec!["wt.orphan".into()];
        }
        let files = w.dirty + w.ignored.len();
        return if files > 0 || w.detached_work { vec![unsaved(files, w.detached_work as usize, 0)] } else { vec![] };
    }
    let bare = !dot.exists();
    let files = match if bare { Ok((0, vec![])) } else { leftovers(path, None) } {
        Ok((d, i)) => d + i.len(),
        Err(e) => return failed(e),
    };
    let mut ask = vec!["rev-list", "--count", "--branches", "--tags"];
    if git(path, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_ok() {
        ask.push("HEAD");
    }
    ask.extend(["--not", "--remotes"]);
    let commits = match git(path, &ask) {
        Ok(s) => s.trim().parse().unwrap_or(0),
        Err(e) => return failed(e),
    };
    let stashes = git(path, &["stash", "list"]).map_or(0, |s| s.lines().count());
    let mut out = Vec::new();
    // У зеркал и голых копий ветки лежат без отметок о сервере, поэтому смотрим только на его адрес.
    let served = git(path, &["remote"]).is_ok_and(|s| !s.trim().is_empty());
    if !served && commits > 0 {
        out.push(Msg::new("err.no_server").with("name", name));
    }
    if files > 0 || stashes > 0 || (served && commits > 0) {
        out.push(unsaved(files, commits, stashes));
    }
    let trees = if bare { Path::new(path).join("worktrees") } else { dot.join("worktrees") };
    let away = std::fs::read_dir(trees).into_iter().flatten().flatten().any(|e| {
        let to = std::fs::read_to_string(e.path().join("gitdir")).unwrap_or_default();
        Path::new(to.trim()).canonicalize().is_ok_and(|p| !p.starts_with(root))
    });
    if away {
        out.push(Msg::new("err.has_trees").with("name", name));
    }
    out
}

/// Всё ли внутри этого пути уже лежит на сервере git. `path` — репозиторий или его часть.
pub fn on_server(path: &str, home: &str) -> bool {
    let Some(repo) = Path::new(path).ancestors().take_while(|a| a.starts_with(home)).find(|a| a.join(".git").exists()) else {
        return false;
    };
    let top = repo.to_string_lossy();
    let rel = Path::new(path).strip_prefix(repo).unwrap_or(Path::new("")).to_string_lossy().into_owned();
    let rel = if rel.is_empty() { "." } else { rel.as_str() };
    let empty = |args: &[&str]| git(&top, args).is_ok_and(|s| matches!(s.trim(), "" | "0"));
    let served = git(&top, &["for-each-ref", "--count=1", "refs/remotes"]).is_ok_and(|s| !s.trim().is_empty());
    if !served || !has_tracked(&top, rel) {
        return false;
    }
    if rel == "." && repo.join(".git").is_dir() {
        return loss(&top, &top).is_empty();
    }
    let lone = leftovers_in(&top, rel);
    lone && empty(&["rev-list", "--count", "HEAD", "--not", "--remotes", "--", rel])
}

fn leftovers_in(repo: &str, rel: &str) -> bool {
    let Ok(s) = git(repo, &["status", "--porcelain=v1", "-z", "--ignored=matching", "--untracked-files=normal", "--", rel]) else { return false };
    s.split('\0').filter(|r| r.len() > 3).all(|r| {
        r.starts_with("!!") && rebuildable(r[3..].trim_end_matches('/').rsplit('/').next().unwrap_or(""))
    })
}

pub fn inspect(path: &str) -> Worktree {
    let mut w = Worktree::default();
    let Some(admin) = worktree_admin(path) else {
        w.error = Some("not a worktree".into());
        return w;
    };
    if !Path::new(&admin).is_dir() {
        w.orphan = true;
        return w;
    }
    w.locked = Path::new(&admin).join("locked").exists();
    w.main_repo = Path::new(&admin)
        .ancestors()
        .nth(3)
        .map(|p| p.to_string_lossy().into_owned());
    match leftovers(path, w.main_repo.as_deref()) {
        Err(e) => w.error = Some(e),
        Ok((dirty, ignored)) => (w.dirty, w.ignored) = (dirty, ignored),
    }
    match git(path, &["symbolic-ref", "--quiet", "--short", "HEAD"]) {
        Ok(b) => w.branch = Some(b.trim().to_string()),
        Err(_) => match git(path, &["for-each-ref", "--contains", "HEAD", "--count=1", "refs/heads", "refs/remotes", "refs/tags"]) {
            Ok(s) => w.detached_work = s.trim().is_empty(),
            Err(e) => w.error = Some(e),
        },
    }
    // Незавершённый rebase или merge — тоже чья-то работа.
    for f in ["rebase-merge", "rebase-apply", "MERGE_HEAD", "CHERRY_PICK_HEAD", "BISECT_LOG"] {
        if Path::new(&admin).join(f).exists() {
            w.dirty += 1;
        }
    }
    // Дальше только про законченную работу: у остальных ответ уже ясен.
    if w.clean() {
        w.merged = merged_into(path, w.branch.as_deref());
        let count = |s: String| s.trim().parse().unwrap_or(0);
        w.unpushed = git(path, &["rev-list", "--count", "HEAD", "--not", "--remotes", "--branches=mai[n]", "--branches=maste[r]"]).map(count).unwrap_or(0);
        if let (Some(b), Ok(s)) = (&w.branch, git(path, &["stash", "list", "--format=%gs"])) {
            w.stashes = s.lines().filter(|l| l.contains(&format!("n {b}: "))).count();
        }
    }
    w
}

/// Основная ветка, где уже есть вся работа из HEAD, в том числе после squash.
fn merged_into(path: &str, own: Option<&str>) -> Option<String> {
    let mut bases = Vec::new();
    if let Ok(s) = git(path, &["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"]) {
        bases.push(s.trim().to_string());
    }
    for b in ["main", "master", "origin/main", "origin/master"] {
        if !bases.iter().any(|x| x == b) {
            bases.push(b.to_string());
        }
    }
    bases.retain(|b| own != Some(b.as_str()));
    let ask = |args: &[&str]| git(path, args).map(|s| s.trim().to_string());
    bases.retain(|b| ask(&["rev-parse", "--verify", "--quiet", &format!("{b}^{{commit}}")]).is_ok());
    if let Some(b) = bases.iter().find(|b| ask(&["merge-base", "--is-ancestor", "HEAD", b]).is_ok()) {
        return Some(b.clone());
    }
    // Пробное слияние пишет объекты. Направляем их во временную папку, хранилище человека не меняем.
    let common = ask(&["rev-parse", "--path-format=absolute", "--git-common-dir"]).ok()?;
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("space-safer-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&tmp).ok()?;
    let objects = format!("{common}/objects");
    let env = [("GIT_OBJECT_DIRECTORY", tmp.to_str()?), ("GIT_ALTERNATE_OBJECT_DIRECTORIES", objects.as_str())];
    let hit = bases.into_iter().find(|b| {
        // Слияние ничего не добавляет, значит всё уже там.
        let tree = ask(&["rev-parse", &format!("{b}^{{tree}}")]);
        let after = git_with(path, &["merge-tree", "--write-tree", b, "HEAD"], &env).map(|s| s.trim().to_string());
        tree.is_ok() && tree == after
    });
    let _ = std::fs::remove_dir_all(&tmp);
    hit
}

/// Отслеживает ли git что-то внутри каталога.
pub fn has_tracked(parent: &str, name: &str) -> bool {
    match git(parent, &["ls-files", "-z", "--", name]) {
        Ok(s) => !s.is_empty(),
        Err(e) => !e.contains("not a git repository"),
    }
}
