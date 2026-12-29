//! Последняя проверка перед удалением. Список находок мог устареть за минуту, поэтому диск смотрим заново:
//! не открыт ли файл, не пишет ли туда кто-то прямо сейчас, нет ли внутри защищённого или работы без копии в git.
use crate::msg::Msg;
use crate::sys::{self, DirBuf};
use crate::{git, now};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering::*};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Что нельзя удалить ни кнопкой, ни автоочисткой.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Shield {
    pub keys: bool,
    pub photos: bool,
    pub bases: bool,
    /// Папки, которые добавил человек.
    pub own: Vec<String>,
}
impl Default for Shield {
    fn default() -> Shield {
        Shield { keys: true, photos: true, bases: true, own: vec![] }
    }
}

const KEYS: &[&str] = &[
    ".ssh", ".gnupg", ".aws", ".kube", ".azure", ".password-store", ".config/gcloud", ".config/gh", ".config/op",
    "Library/Keychains", "Library/Group Containers/2BUA8C4S2C.com.1password",
    "Library/Application Support/1Password", "Library/Application Support/Bitwarden",
    "Library/Containers/com.bitwarden.desktop", "Library/Application Support/KeePassXC",
];
const PHOTOS: &[&str] = &["Pictures"];
const BASES: &[&str] = &[
    "Library/Application Support/Postgres", "Library/Application Support/MongoDB",
    "Library/Containers/com.docker.docker", "Library/Group Containers/HUAQ24HBR6.dev.orbstack", ".orbstack",
];

pub fn inside(path: &str, dir: &str) -> bool {
    path.strip_prefix(dir).is_some_and(|r| r.is_empty() || r.starts_with('/'))
}

impl Shield {
    /// Защищённое место, которое задевает удаление этого пути: сам путь, что-то над ним или под ним.
    pub fn place(&self, path: &str, home: &str) -> Option<Msg> {
        let hit = |p: &str| inside(path, p) || (inside(p, path) && Path::new(p).exists());
        let say = |code, p: &str| Some(Msg::new(code).with("name", p.rsplit('/').next().unwrap_or(p)));
        if let Some(p) = self.own.iter().find(|p| hit(p)) {
            return say("shield.own", p);
        }
        for (on, code, list) in [(self.keys, "shield.keys", KEYS), (self.photos, "shield.photos", PHOTOS), (self.bases, "shield.bases", BASES)] {
            if let Some(p) = list.iter().filter(|_| on).map(|r| format!("{home}/{r}")).find(|p| hit(p)) {
                return say(code, &p);
            }
        }
        None
    }

    /// Лежит ли путь в защищённом месте. В отличие от `place`, папки над защищённым сюда не входят.
    pub fn covers(&self, path: &str, home: &str) -> bool {
        self.own.iter().any(|p| inside(path, p))
            || path.strip_prefix(home).and_then(|r| r.strip_prefix('/')).is_some_and(|r| {
                [(self.keys, KEYS), (self.photos, PHOTOS), (self.bases, BASES)].iter().any(|(on, list)| *on && list.iter().any(|p| inside(r, p)))
            })
    }

    /// То же по имени файла или папки, где бы они ни лежали.
    pub fn name(&self, name: &str) -> Option<&'static str> {
        let low = name.to_ascii_lowercase();
        let ext = low.rsplit_once('.').map_or("", |x| x.1);
        let is = |on: bool, code, hit: bool| (on && hit).then_some(code);
        is(self.keys, "shield.keys", matches!(ext, "kdbx" | "keychain-db" | "keychain" | "p12" | "pfx" | "agilekeychain" | "opvault")
            || matches!(low.as_str(), "id_rsa" | "id_ed25519" | "id_ecdsa"))
            .or(is(self.photos, "shield.photos", matches!(ext, "photoslibrary" | "photolibrary" | "aplibrary" | "lrlibrary" | "lrcat")))
            .or(is(self.bases, "shield.bases", low == "pg_version" || (matches!(ext, "sqlite" | "sqlite3" | "sqlitedb" | "db" | "realm" | "mdb" | "accdb") && low != "thumbs.db")))
    }

    pub fn tidy(mut self) -> Shield {
        self.own = self.own.iter().map(|p| crate::tree::user_path(p.trim_end_matches('/')).to_string()).filter(|p| p.starts_with('/')).collect();
        self.own.sort();
        self.own.dedup();
        self
    }
}

/// Что именно проверять. Кеши пересоздаются сами, поэтому свежие правки в них не беда.
#[derive(Clone, Copy, Default)]
pub struct How {
    /// Искать защищённое по именам внутри.
    pub names: bool,
    pub recent: bool,
    /// Программа, работающая в папке проекта рядом.
    pub near: bool,
    pub repos: bool,
}
impl How {
    pub const ALL: How = How { names: true, recent: true, near: false, repos: true };
}

/// Отказ. Если причины мягкие, человек может прочитать их и всё равно отправить в Корзину.
#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    pub main: Msg,
    pub soft: Vec<Msg>,
}
impl From<Msg> for Refusal {
    fn from(main: Msg) -> Refusal {
        Refusal { main, soft: vec![] }
    }
}

#[derive(Default)]
struct Seen {
    newest: i64,
    repos: Vec<String>,
    marked: Option<(&'static str, String)>,
    unread: Option<String>,
}

const VDIR: u32 = 2;

/// Обходит папку в несколько потоков: сотни тысяч файлов за секунду.
fn walk(root: &str, shield: &Shield, how: How) -> Seen {
    let mut seen = Seen::default();
    let Ok(m) = std::fs::symlink_metadata(root) else { return seen };
    use std::os::unix::fs::MetadataExt;
    seen.newest = m.mtime();
    let base = root.rsplit('/').next().unwrap_or(root);
    if how.names {
        seen.marked = shield.name(base).map(|c| (c, base.to_string()));
    }
    if !m.is_dir() {
        return seen;
    }
    // Второе поле: внутри зависимостей и сборки. Чужие тестовые базы и ключи в них никому не дороги.
    let jobs = Mutex::new(vec![(root.to_string(), git::rebuildable(base))]);
    let left = AtomicUsize::new(1);
    let all = Mutex::new(seen);
    std::thread::scope(|s| {
        for _ in 0..crate::scan::default_threads().min(8) {
            s.spawn(|| {
                let mut buf = DirBuf::default();
                let mut mine = Seen::default();
                while left.load(Acquire) > 0 {
                    let Some((dir, made)) = jobs.lock().unwrap().pop() else {
                        std::thread::sleep(Duration::from_micros(200));
                        continue;
                    };
                    let mut next = Vec::new();
                    let mut bare = 0;
                    let read = sys::read_dir_bulk(&dir, &mut buf, |e| {
                        let folder = e.kind == VDIR;
                        if e.name != ".DS_Store" {
                            mine.newest = mine.newest.max(e.mtime as i64);
                        }
                        if e.name == ".git" {
                            mine.repos.push(dir.clone());
                            return; // git сам расскажет, что внутри
                        }
                        bare += (e.name == "HEAD" || (folder && matches!(e.name, "objects" | "refs"))) as u32;
                        if how.names && !made && mine.marked.is_none() {
                            mine.marked = shield.name(e.name).map(|c| (c, e.name.to_string()));
                        }
                        if folder && !e.mountpoint {
                            next.push((crate::scan::join(&dir, e.name), made || git::rebuildable(e.name)));
                        }
                    });
                    if read.is_err() {
                        mine.unread.get_or_insert(dir.clone());
                    }
                    if bare == 3 {
                        mine.repos.push(dir);
                        next.clear();
                    }
                    left.fetch_add(next.len(), AcqRel);
                    jobs.lock().unwrap().extend(next);
                    left.fetch_sub(1, AcqRel);
                }
                let mut a = all.lock().unwrap();
                a.newest = a.newest.max(mine.newest);
                a.repos.append(&mut mine.repos);
                a.marked = a.marked.take().or(mine.marked);
                a.unread = a.unread.take().or(mine.unread);
            });
        }
    });
    let mut seen = all.into_inner().unwrap();
    seen.repos.sort();
    seen
}

/// Что пропадёт вместе с этими репозиториями. Один ответ на самый первый из них.
fn unsaved(repos: &[String], root: &str) -> Vec<Msg> {
    let next = AtomicUsize::new(0);
    let found = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..repos.len().min(8) {
            s.spawn(|| {
                while let Some((n, r)) = Some(next.fetch_add(1, Relaxed)).and_then(|n| Some((n, repos.get(n)?))) {
                    let v = git::loss(r, root);
                    if !v.is_empty() {
                        found.lock().unwrap().push((n, v));
                    }
                }
            });
        }
    });
    let mut v = found.into_inner().unwrap();
    v.sort_by_key(|x| x.0);
    let more = v.len().saturating_sub(1);
    let mut out = v.into_iter().next().map(|x| x.1).unwrap_or_default();
    if more > 0 {
        out.push(Msg::new("err.more_repos").with("n", more));
    }
    out
}

pub struct Guard {
    pub home: String,
    pub shield: Shield,
    /// Правка моложе стольких секунд означает, что с этим ещё работают.
    pub recent: i64,
    used: Mutex<Option<(Instant, Vec<sys::User>)>>,
}
impl Guard {
    pub fn new(home: &str, shield: Shield) -> Guard {
        Guard { home: home.into(), shield, recent: 600, used: Mutex::new(None) }
    }

    /// Кто держит открытым что-то внутри. Список процессов живёт пару секунд, дальше читаем заново.
    fn using(&self, path: &str, cwd_only: bool) -> Option<String> {
        let mut u = self.used.lock().unwrap();
        if u.as_ref().is_none_or(|x| x.0.elapsed() > Duration::from_secs(2)) {
            *u = Some((Instant::now(), sys::open_files()));
        }
        u.as_ref()?.1.iter().find(|x| (x.cwd || !cwd_only) && inside(&x.path, path)).map(|x| x.name.clone())
    }

    /// `sure`: коды мягких причин, которые человек уже прочитал и принял.
    pub fn check(&self, path: &str, how: How, sure: &[String]) -> Result<(), Refusal> {
        if let Some(m) = self.shield.place(path, &self.home) {
            return Err(m.into());
        }
        if let Some(name) = self.using(path, false) {
            return Err(Msg::new("err.open").with("name", name).into());
        }
        let mut soft = Vec::new();
        if how.near
            && let Some(name) = Path::new(path).parent().and_then(|p| self.using(&p.to_string_lossy(), true))
        {
            soft.push(Msg::new("err.near").with("name", name));
        }
        if how.names || how.recent || how.repos {
            let seen = walk(path, &self.shield, how);
            if let Some((code, name)) = seen.marked {
                return Err(Msg::new(code).with("name", name).into());
            }
            let ago = now() - seen.newest;
            if how.recent && ago < self.recent {
                soft.push(Msg::new("err.recent").with("n", (ago / 60).max(1)));
            }
            if how.repos {
                soft.extend(unsaved(&seen.repos, path));
                if let Some(d) = seen.unread {
                    soft.push(Msg::new("err.unread").with("name", d.rsplit('/').next().unwrap_or(&d)));
                }
            }
        }
        let known: BTreeSet<&str> = sure.iter().map(String::as_str).collect();
        match soft.iter().find(|m| !known.contains(m.code)) {
            Some(m) => Err(Refusal { main: m.clone(), soft }),
            None => Ok(()),
        }
    }
}
