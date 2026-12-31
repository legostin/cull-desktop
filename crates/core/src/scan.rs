//! Параллельный обход диска.
use crate::kind::{self, KINDS};
use crate::sys::{self, DirBuf, VDIR, VREG};
use crate::tree::*;
use std::collections::hash_map::Entry::{Occupied, Vacant};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Condvar, Mutex};

#[derive(Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub bytes: AtomicU64,
    pub cancel: AtomicBool,
}

struct Job {
    id: u32,
    path: String,
}

struct Queue {
    jobs: Mutex<Vec<Job>>,
    ready: Condvar,
    /// Задачи в очереди и в работе. Ноль — обход закончен.
    pending: AtomicUsize,
    /// Один из потоков упал: остальным ждать нечего.
    broken: AtomicBool,
}

struct Alarm<'a>(&'a Queue);
impl Drop for Alarm<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.broken.store(true, Release);
            let _g = self.0.jobs.lock();
            self.0.ready.notify_all();
        }
    }
}

const SHARDS: usize = 64;

/// Больше восьми потоков APFS не ускоряют, а только нагревают процессор.
pub fn default_threads() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8)
}

fn marker(name: &str) -> u16 {
    match name {
        ".git" => F_GITFILE,
        "package.json" => F_PKGJSON,
        "Cargo.toml" => F_CARGO,
        "pyvenv.cfg" => F_PYVENV,
        "CACHEDIR.TAG" => F_CACHETAG,
        "Podfile" => F_PODFILE,
        "build.gradle" | "build.gradle.kts" => F_GRADLE,
        _ => 0,
    }
}

pub fn scan(root: &str, skip: &HashSet<String>, threads: usize, progress: &Progress) -> Tree {
    scan_beside(root, skip, threads, progress, &|_| false)
}

/// Обход новой папки рядом с готовым деревом. `taken` — общие данные, уже посчитанные в другом месте:
/// иначе каждый новый клон APFS прибавлял бы полный размер, хотя места почти не занимает.
pub fn scan_beside(
    root: &str,
    skip: &HashSet<String>,
    threads: usize,
    progress: &Progress,
    taken: &(dyn Fn(u64) -> bool + Sync),
) -> Tree {
    let q = Queue {
        jobs: Mutex::new(vec![Job { id: 0, path: root.to_string() }]),
        ready: Condvar::new(),
        pending: AtomicUsize::new(1),
        broken: AtomicBool::new(false),
    };
    let next_id = AtomicU32::new(1);
    let links: Vec<Mutex<HashMap<u64, u32>>> = (0..SHARDS).map(|_| Default::default()).collect();
    let parts: Vec<(Vec<(u32, Node)>, Vec<u8>)> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads.max(1))
            .map(|_| s.spawn(|| worker(&q, &next_id, &links, skip, progress, taken)))
            .collect();
        handles.into_iter().map(|h| h.join().expect("поток сканера")).collect()
    });
    let mut t = Tree {
        root_path: root.to_string(),
        nodes: vec![Node::new(NONE, F_DEAD); next_id.load(Relaxed) as usize],
        names: Vec::with_capacity(parts.iter().map(|p| p.1.len()).sum()),
        ..Default::default()
    };
    for (nodes, names) in parts {
        let base = t.names.len() as u32;
        t.names.extend_from_slice(&names);
        for (id, mut n) in nodes {
            // Имя каталога пишет поток, нашедший его; содержимое — поток, прочитавший его.
            let slot = &mut t.nodes[id as usize];
            if n.name_len > 0 {
                n.name_off += base;
                if slot.flags & F_DEAD == 0 {
                    slot.name_off = n.name_off;
                    slot.name_len = n.name_len;
                    slot.ino = n.ino;
                    slot.parent = n.parent;
                } else {
                    *slot = n;
                }
            } else {
                let (o, l, i, p) = (slot.name_off, slot.name_len, slot.ino, slot.parent);
                let had = slot.flags & F_DEAD == 0;
                *slot = n;
                if had {
                    (slot.name_off, slot.name_len, slot.ino, slot.parent) = (o, l, i, p);
                }
            }
        }
    }
    t.links = links.into_iter().flat_map(|m| m.into_inner().unwrap()).collect();
    t.link_and_sum();
    t
}

fn worker(
    q: &Queue,
    next_id: &AtomicU32,
    links: &[Mutex<HashMap<u64, u32>>],
    skip: &HashSet<String>,
    progress: &Progress,
    taken: &(dyn Fn(u64) -> bool + Sync),
) -> (Vec<(u32, Node)>, Vec<u8>) {
    let mut out = Vec::new();
    let mut names = Vec::new();
    let mut buf = DirBuf::default();
    let mut local: Vec<Job> = Vec::new();
    let _alarm = Alarm(q);
    loop {
        let job = match local.pop() {
            Some(j) => j,
            None => {
                let mut g = q.jobs.lock().unwrap();
                loop {
                    if let Some(j) = g.pop() {
                        break j;
                    }
                    if q.pending.load(Acquire) == 0 || q.broken.load(Acquire) {
                        return (out, names);
                    }
                    g = q.ready.wait(g).unwrap();
                }
            }
        };
        let mut node = Node::new(NONE, F_DIR);
        let guest = borrowed(&job.path);
        let mut found = 0;
        let mut bytes = 0;
        let mut mix = [0u64; KINDS];
        if !progress.cancel.load(Relaxed) {
            let mut put = |names: &mut Vec<u8>, e: &sys::RawEntry, mut n: Node| {
                let id = next_id.fetch_add(1, Relaxed);
                n.name_off = names.len() as u32;
                n.name_len = e.name.len() as u16;
                n.ino = e.ino;
                names.extend_from_slice(e.name.as_bytes());
                out.push((id, n));
                id
            };
            let res = sys::read_dir_bulk(&job.path, &mut buf, |e| {
                if e.kind == VDIR {
                    if e.mountpoint {
                        return;
                    }
                    let path = join(&job.path, e.name);
                    let hidden = !skip.is_empty() && skip.contains(user_path(&path));
                    let flags = if hidden { F_DIR | F_DENIED } else { F_DIR };
                    let id = put(&mut names, &e, Node::new(job.id, flags));
                    if !hidden {
                        local.push(Job { id, path });
                        found += 1;
                    }
                    return;
                }
                node.mtime = node.mtime.max(e.mtime);
                let mut size = e.alloc;
                if e.kind == VREG {
                    node.flags |= marker(e.name);
                    if e.shared.is_some_and(|k| guest || taken(k)) {
                        size = 0;
                    } else if let Some(key) = e.shared {
                        let mut m = links[key as usize % SHARDS].lock().unwrap();
                        match m.entry(key) {
                            Occupied(_) => size = 0,
                            Vacant(v) => {
                                v.insert(job.id);
                            }
                        }
                    }
                }
                bytes += size;
                if e.alloc >= BIG {
                    let mut n = Node::new(job.id, 0);
                    (n.size, n.files, n.mtime) = (size, 1, e.mtime);
                    n.mix[0] = kind::of(e.name);
                    put(&mut names, &e, n);
                } else {
                    node.own += size;
                    mix[kind::of(e.name) as usize] += size;
                    node.own_files += 1;
                }
            });
            if res.is_err() {
                node.flags |= F_DENIED;
            }
        }
        node.mix = kind::pack(&mix);
        node.size = node.own;
        node.files = node.own_files;
        progress.files.fetch_add(node.own_files as u64, Relaxed);
        progress.bytes.fetch_add(bytes, Relaxed);
        out.push((job.id, node));
        q.pending.fetch_add(found, AcqRel);
        // Делимся работой: себе оставляем немного, остальное — другим потокам.
        if local.len() > 4 {
            let mut g = q.jobs.lock().unwrap();
            if g.len() < 256 {
                let half = local.len() / 2;
                g.extend(local.drain(..half));
                q.ready.notify_all();
            }
        } else if found > 0 && local.len() > 1 {
            let mut g = q.jobs.lock().unwrap();
            if g.is_empty() {
                g.push(local.remove(0));
                q.ready.notify_one();
            }
        }
        if q.pending.fetch_sub(1, AcqRel) == 1 {
            let _g = q.jobs.lock().unwrap();
            q.ready.notify_all();
        }
    }
}

/// Копии, которые Chromium снимает с самого себя при запуске: их данные принадлежат программе.
fn borrowed(dir: &str) -> bool {
    dir.contains(".code_sign_clone/")
}

pub fn join(dir: &str, name: &str) -> String {
    let mut s = String::with_capacity(dir.len() + name.len() + 1);
    s.push_str(dir);
    if !dir.ends_with('/') {
        s.push('/');
    }
    s.push_str(name);
    s
}

/// Читает один каталог без захода внутрь — для точечного обновления.
pub fn list(path: &str, buf: &mut DirBuf) -> std::io::Result<Listing> {
    let mut l = Listing::default();
    let guest = borrowed(path);
    sys::read_dir_bulk(path, buf, |e| {
        let dir = e.kind == VDIR;
        if dir && e.mountpoint {
            return;
        }
        let alloc = if guest && e.shared.is_some() { 0 } else { e.alloc };
        if !dir {
            l.mtime = l.mtime.max(e.mtime);
            if e.kind == VREG {
                l.flags |= marker(e.name);
            }
            if alloc < BIG {
                match e.shared {
                    Some(key) => l.linked.push((key, alloc, kind::of(e.name))),
                    None => {
                        l.small += alloc;
                        l.small_files += 1;
                        l.mix[kind::of(e.name) as usize] += alloc;
                    }
                }
                return;
            }
        }
        l.entries.push(Entry {
            name: e.name.to_string(),
            dir,
            size: alloc,
            mtime: e.mtime,
            ino: e.ino,
            shared: e.shared,
        });
    })?;
    Ok(l)
}
