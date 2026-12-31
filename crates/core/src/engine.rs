//! Держит дерево в актуальном состоянии: снимок, полный скан, точечные обновления.
use crate::scan::{self, Progress};
use crate::sys::DirBuf;
use crate::tree::{F_DENIED, Listing, NONE, Tree, user_path};
use crate::watch::{Change, Watcher, current_event_id};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::*};
use std::sync::mpsc::{Receiver, channel};
use parking_lot::{Mutex, RwLock};
use std::sync::Arc;

pub struct Engine {
    pub root: String,
    pub snapshot: PathBuf,
    skip: RwLock<HashSet<String>>,
    pub tree: RwLock<Tree>,
    pub progress: RwLock<Arc<Progress>>,
    pub scanning: AtomicBool,
    pub scanned_at: AtomicI64,
    /// Растёт при каждом изменении дерева.
    pub epoch: AtomicU64,
    last_event: AtomicU64,
    watch: Mutex<Option<(Watcher, Receiver<Change>)>>,
    update: Mutex<()>,
    /// Изменённые каталоги, до которых ещё не дошла очередь: сколько бы раз каталог ни менялся,
    /// он читается один раз.
    pending: Mutex<BTreeMap<String, bool>>,
    /// Номер последнего события, попавшего в очередь.
    heard: AtomicU64,
    /// Подробности потеряны, нужен полный скан. До него номер события не двигаем.
    owed: AtomicBool,
    /// Что удалили, пока шёл полный скан: в новом дереве эти папки читаем ещё раз.
    late: Mutex<BTreeMap<String, bool>>,
    /// Когда и на какой версии дерева записан снимок.
    saved: Mutex<(i64, u64)>,
}

/// Сколько каталогов в очереди заставляет подумать, не дешевле ли прочитать всё заново.
const MANY: usize = 60_000;
/// Раз в неделю диск читаем целиком: мелкие неточности в размерах иначе копятся.
pub const WEEK: i64 = 7 * 86_400;

/// Что удалось поднять с диска при запуске.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kept {
    No,
    /// Показывать можно, но нужен полный скан.
    Old,
    Good,
}

/// Снимает флаг, даже если работа оборвалась внутренней ошибкой.
struct Off<'a>(&'a AtomicBool);
impl Drop for Off<'_> {
    fn drop(&mut self) {
        self.0.store(false, Release);
    }
}

/// Ошибка посреди обновления могла оставить дерево недописанным: тогда нужен полный скан.
struct Doubt<'a>(&'a AtomicBool);
impl Drop for Doubt<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.store(true, Release);
        }
    }
}

impl Engine {
    pub fn new(root: &str, skip: HashSet<String>, snapshot: PathBuf) -> Engine {
        Engine {
            root: root.to_string(),
            snapshot,
            skip: RwLock::new(skip),
            tree: Default::default(),
            progress: Default::default(),
            scanning: AtomicBool::new(false),
            scanned_at: AtomicI64::new(0),
            epoch: AtomicU64::new(0),
            last_event: AtomicU64::new(0),
            watch: Mutex::new(None),
            update: Mutex::new(()),
            pending: Default::default(),
            heard: AtomicU64::new(0),
            owed: AtomicBool::new(false),
            late: Default::default(),
            saved: Default::default(),
        }
    }

    pub fn ready(&self) -> bool {
        !self.tree.read().nodes.is_empty()
    }

    /// Папки, куда без разрешения не заглядываем.
    pub fn skipped(&self) -> HashSet<String> {
        self.skip.read().clone()
    }
    pub fn set_skip(&self, skip: HashSet<String>) {
        *self.skip.write() = skip;
    }

    /// Поднимает прошлый снимок и подписывается на всё, что изменилось с тех пор.
    /// Снимок старше недели только показываем: догонять его по событиям долго и ненадёжно.
    pub fn restore(&self) -> Kept {
        let Ok((t, event, ts)) = Tree::load(&self.snapshot) else { return Kept::No };
        if t.root_path != self.root || event > current_event_id() {
            return Kept::No;
        }
        let old = crate::now() - ts > WEEK;
        *self.tree.write() = t;
        self.scanned_at.store(ts, Release);
        self.last_event.store(event, Release);
        let epoch = self.epoch.fetch_add(1, AcqRel) + 1;
        let written = std::fs::metadata(&self.snapshot)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs() as i64);
        *self.saved.lock() = (written, epoch);
        if old {
            return Kept::Old;
        }
        self.subscribe(event);
        Kept::Good
    }

    fn subscribe(&self, since: u64) {
        let (tx, rx) = channel();
        *self.watch.lock() =
            Watcher::start(user_path(&self.root), since, 1.0, tx).map(|w| (w, rx));
    }

    /// Полный скан. Возвращает false, если скан уже идёт или отменён.
    pub fn full_scan(&self) -> bool {
        if self.scanning.swap(true, AcqRel) {
            return false;
        }
        let _on = Off(&self.scanning);
        self.late.lock().clear();
        let progress = Arc::new(Progress::default());
        *self.progress.write() = progress.clone();
        // Номер события берём до скана: изменения во время обхода догоним после.
        let event = current_event_id();
        let skip = self.skip.read().clone();
        let t = scan::scan(&self.root, &skip, scan::default_threads(), &progress);
        let done = !progress.cancel.load(Acquire);
        if done {
            // Сам обход дерево не трогает, поэтому удаление его не ждёт. Ждём только замену.
            let _busy = self.update.lock();
            // Обход оставляет разреженную память: перечитанный снимок занимает втрое меньше.
            let ts = crate::now();
            let t = t
                .save(&self.snapshot, event, ts)
                .and_then(|_| Tree::load(&self.snapshot))
                .map(|x| x.0)
                .unwrap_or(t);
            *self.tree.write() = t;
            self.last_event.store(event, Release);
            self.scanned_at.store(ts, Release);
            self.pending.lock().clear();
            self.heard.store(event, Release);
            self.owed.store(false, Release);
            let epoch = self.epoch.fetch_add(1, AcqRel) + 1;
            *self.saved.lock() = (ts, epoch);
            self.subscribe(event);
        }
        let late = std::mem::take(&mut *self.late.lock());
        if done && !late.is_empty() {
            self.refresh(late);
        }
        done
    }

    pub fn cancel(&self) {
        self.progress.read().cancel.store(true, Release);
    }

    /// Забирает события в очередь. Диск при этом не трогается.
    pub fn collect(&self) {
        let g = self.watch.lock();
        let Some((_, rx)) = g.as_ref() else { return };
        let root = user_path(&self.root);
        let mut dirs = self.pending.lock();
        for c in rx.try_iter() {
            let (p, deep, id) = match c {
                Change::Dir(p, id) => (p, false, id),
                Change::Subtree(p, id) => (p, true, id),
            };
            self.heard.fetch_max(id, AcqRel);
            let p = user_path(&p);
            if deep && p == root {
                self.owed.store(true, Release);
            } else {
                *dirs.entry(p.to_string()).or_default() |= deep;
            }
        }
    }

    /// Применяет накопившиеся события. Возвращает число обновлённых каталогов.
    /// Если без полного скана не обойтись, он пройдёт не чаще раза в `full_after` секунд. Раз в неделю он проходит всегда.
    pub fn catch_up(&self, full_after: i64) -> usize {
        if self.scanning.load(Acquire) || !self.ready() {
            return 0;
        }
        self.collect();
        let heard = self.heard.load(Acquire);
        let dirs = {
            let mut p = self.pending.lock();
            if p.len() > MANY && p.len() * 3 > self.tree.read().nodes.len() {
                p.clear();
                self.owed.store(true, Release);
            }
            std::mem::take(&mut *p)
        };
        let age = crate::now() - self.scanned_at.load(Acquire);
        if age >= WEEK || (self.owed.load(Acquire) && age >= full_after) {
            self.full_scan();
            return 1;
        }
        if dirs.is_empty() {
            return 0;
        }
        let n = self.refresh(dirs);
        if !self.owed.load(Acquire) {
            self.last_event.fetch_max(heard, AcqRel);
        }
        n
    }

    /// Перечитывает указанные каталоги (true — вместе со всем содержимым).
    pub fn refresh(&self, dirs: BTreeMap<String, bool>) -> usize {
        let _busy = self.update.lock();
        let _doubt = Doubt(&self.owed);
        let skip = self.skip.read().clone();
        let quiet = Progress::default();
        let mut buf = DirBuf::default();
        let mut done = 0;
        for (path, deep) in dirs {
            // Каталог мог исчезнуть или ещё не попасть в дерево: тогда обновляем ближайшего предка.
            let mut path = path;
            let mut deep = deep;
            let (id, known) = loop {
                let t = self.tree.read();
                match t.find(&path).filter(|&i| t.nodes[i as usize].is_dir()) {
                    Some(i) => {
                        if t.nodes[i as usize].has(F_DENIED) {
                            break (NONE, HashSet::new());
                        }
                        let known: HashSet<String> = t
                            .children(i)
                            .filter(|&c| t.nodes[c as usize].is_dir())
                            .map(|c| t.name(c).to_string())
                            .collect();
                        break (i, known);
                    }
                    None => match path.rfind('/') {
                        Some(cut) if path.len() > 1 => {
                            path.truncate(cut.max(1));
                            deep = false;
                        }
                        _ => break (NONE, HashSet::new()),
                    },
                }
            };
            if id == NONE {
                continue;
            }
            let real = self.real(&path);
            let list = match scan::list(&real, &mut buf) {
                Ok(l) => l,
                // Каталог удалён: об этом придёт событие и для родителя.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(_) => Listing { flags: F_DENIED, ..Default::default() },
            };
            let mut fresh = HashMap::new();
            for e in list.entries.iter().filter(|e| e.dir) {
                let p = scan::join(&real, &e.name);
                if (deep || !known.contains(&e.name)) && !skip.contains(user_path(&p)) {
                    let sub = {
                        let t = self.tree.read();
                        let old = t.child(id, &e.name);
                        scan::scan_beside(&p, &skip, if deep { 8 } else { 2 }, &quiet, &|key| {
                            t.counted(key, old) || fresh.values().any(|f: &Tree| f.links.contains_key(&key))
                        })
                    };
                    fresh.insert(e.name.clone(), sub);
                }
            }
            self.tree.write().refresh(id, list, fresh);
            done += 1;
        }
        self.tree.write().compact();
        self.epoch.fetch_add(1, AcqRel);
        done
    }

    /// Обновляет родителей удалённых путей сразу, не дожидаясь событий.
    pub fn removed(&self, paths: &[String]) {
        let dirs: BTreeMap<String, bool> = paths
            .iter()
            .filter_map(|p| p.rfind('/').map(|i| (p[..i.max(1)].to_string(), false)))
            .collect();
        if self.scanning.load(Acquire) {
            self.late.lock().extend(dirs.clone());
        }
        self.refresh(dirs);
    }

    /// Настоящий путь на томе данных по пути, который видит пользователь.
    pub fn real(&self, path: &str) -> String {
        let user_root = user_path(&self.root);
        let rest = path.strip_prefix(user_root).unwrap_or(path).trim_start_matches('/');
        if rest.is_empty() { self.root.clone() } else { scan::join(&self.root, rest) }
    }

    fn save_locked(&self) -> std::io::Result<()> {
        self.tree.read().save(
            &self.snapshot,
            self.last_event.load(Acquire),
            self.scanned_at.load(Acquire),
        )
    }

    pub fn save(&self) -> std::io::Result<()> {
        if !self.ready() || self.scanning.load(Acquire) {
            return Ok(());
        }
        let _busy = self.update.lock();
        self.save_locked()?;
        *self.saved.lock() = (crate::now(), self.epoch.load(Acquire));
        Ok(())
    }

    /// Снимок большой, поэтому пишется, только если он старше `age` секунд и дерево изменилось.
    /// Всё, что случилось после него, система перескажет при следующем запуске.
    pub fn save_if_older(&self, age: i64) -> std::io::Result<()> {
        let (ts, epoch) = *self.saved.lock();
        if crate::now() - ts < age || epoch == self.epoch.load(Acquire) {
            return Ok(());
        }
        self.save()
    }
}
