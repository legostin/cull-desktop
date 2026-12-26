//! Одинаковые файлы. Только по просьбе человека: приходится читать содержимое.
//! Сначала отсеиваем по размеру, потом по краям файла, и только оставшиеся сравниваем целиком.
use crate::msg::Msg;
use crate::tree::*;
use serde::Serialize;
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, MetadataExt};

pub const LEAST: u64 = 10_000_000;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Copy {
    pub path: String,
    pub mtime: i64,
    #[serde(skip)]
    pub ino: u64,
    #[serde(skip)]
    pub nsec: i64,
}
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Group {
    pub size: u64,
    pub copies: Vec<Copy>,
}

/// Файлы одного размера в личных папках. Проекты, программы и служебные папки не трогаем:
/// там копии нужны на своих местах.
pub fn candidates(t: &Tree, home: &str) -> Vec<Vec<String>> {
    let Some(h) = t.find(home) else { return vec![] };
    let mut by: HashMap<u64, Vec<u32>> = HashMap::new();
    let mut stack = vec![h];
    while let Some(i) = stack.pop() {
        for c in t.children(i) {
            let n = &t.nodes[c as usize];
            if n.size < LEAST {
                continue;
            }
            if !n.is_dir() {
                by.entry(n.size).or_default().push(c);
                continue;
            }
            let name = t.name(c);
            let own = name.starts_with('.')
                || name == "node_modules"
                || (i == h && matches!(name, "Library" | "Applications"))
                || name.rsplit_once('.').is_some_and(|(_, e)| e.ends_with("library") || matches!(e, "app" | "bundle" | "sparsebundle"));
            if !own && !crate::kind::is_repo(t, c) {
                stack.push(c);
            }
        }
    }
    let mut v: Vec<_> = by.into_iter().filter(|g| g.1.len() > 1).collect();
    v.sort_by_key(|g| std::cmp::Reverse(g.0));
    v.into_iter().map(|g| g.1.into_iter().map(|i| t.path(i)).collect()).collect()
}

struct Open {
    copy: Copy,
    file: File,
    len: u64,
}

fn open(path: &str) -> Option<Open> {
    let m = std::fs::symlink_metadata(path).ok()?;
    use std::os::macos::fs::MetadataExt as _;
    const DATALESS: u32 = 0x4000_0000;
    // Файл, который лежит только в облаке, чтение заставило бы скачаться.
    if !m.is_file() || m.st_flags() & DATALESS != 0 {
        return None;
    }
    let file = File::open(path).ok()?;
    unsafe { libc::fcntl(file.as_raw_fd(), libc::F_NOCACHE, 1) };
    let copy = Copy { path: path.into(), mtime: m.mtime(), ino: m.ino(), nsec: m.mtime_nsec() };
    Some(Open { copy, file, len: m.len() })
}

/// Где на диске лежат начало, середина и конец. У клонов APFS места совпадают: лишнего они не занимают.
fn places(o: &Open) -> Option<[i64; 3]> {
    let at = |off: u64| {
        let mut l: libc::log2phys = unsafe { std::mem::zeroed() };
        l.l2p_contigbytes = 4096;
        l.l2p_devoffset = off as i64;
        let ok = unsafe { libc::fcntl(o.file.as_raw_fd(), libc::F_LOG2PHYS_EXT, &mut l) } == 0;
        (ok && l.l2p_devoffset > 0).then_some(l.l2p_devoffset)
    };
    let page = |x: u64| x / 4096 * 4096;
    Some([at(0)?, at(page(o.len / 2))?, at(page(o.len.saturating_sub(4096)))?])
}

fn edges(o: &Open) -> Option<Vec<u8>> {
    const N: usize = 16 * 1024;
    let mut b = vec![0u8; 2 * N];
    o.file.read_exact_at(&mut b[..N], 0).ok()?;
    o.file.read_exact_at(&mut b[N..], o.len - N as u64).ok()?;
    Some(b)
}

/// Делит файлы на группы с одинаковым содержимым, читая каждый один раз.
fn split(files: Vec<Open>, stop: &impl Fn() -> bool, read: &mut impl FnMut(u64)) -> Result<Vec<Vec<Open>>, Msg> {
    const CHUNK: usize = 1 << 20;
    let mut live = vec![files];
    let mut done = Vec::new();
    while let Some(mut g) = live.pop() {
        if g.len() < 2 {
            continue;
        }
        loop {
            if stop() {
                return Err("dupes.stopped".into());
            }
            let mut by: HashMap<Vec<u8>, Vec<Open>> = HashMap::new();
            let mut end = false;
            for mut o in g.drain(..) {
                let mut b = Vec::with_capacity(CHUNK);
                // Файл перестал читаться: выбывает.
                let Ok(n) = (&mut o.file).take(CHUNK as u64).read_to_end(&mut b) else { continue };
                read(n as u64);
                end |= n < CHUNK;
                by.entry(b).or_default().push(o);
            }
            let mut parts: Vec<Vec<Open>> = by.into_values().filter(|p| p.len() > 1).collect();
            if end {
                done.append(&mut parts);
                break;
            }
            let Some(first) = parts.pop() else { break };
            live.append(&mut parts);
            g = first;
        }
    }
    Ok(done)
}

/// `step` получает прочитанное и всего кандидатов в байтах.
pub fn find(sets: &[Vec<String>], stop: impl Fn() -> bool, mut step: impl FnMut(u64, u64)) -> Result<Vec<Group>, Msg> {
    let sizes: Vec<u64> = sets
        .iter()
        .map(|s| s.iter().filter_map(|p| std::fs::symlink_metadata(p).ok()).map(|m| m.len()).sum())
        .collect();
    let total: u64 = sizes.iter().sum();
    let mut out = Vec::new();
    let mut before = 0;
    for (set, size) in sets.iter().zip(sizes) {
        let mut by: HashMap<(u64, Vec<u8>), Vec<Open>> = HashMap::new();
        let mut seen = std::collections::HashSet::new();
        for p in set {
            if stop() {
                return Err("dupes.stopped".into());
            }
            let Some(o) = open(p).filter(|o| o.len >= 32 * 1024 && seen.insert(o.copy.ino)) else { continue };
            if let Some(e) = edges(&o) {
                by.entry((o.len, e)).or_default().push(o);
            }
        }
        let mut read = 0;
        for ((len, _), mut files) in by {
            let mut spots = std::collections::HashSet::new();
            files.retain(|o| places(o).is_none_or(|p| spots.insert(p)));
            for g in split(files, &stop, &mut |n| {
                read += n;
                step(before + read.min(size), total);
            })? {
                let mut copies: Vec<Copy> = g.into_iter().map(|o| o.copy).collect();
                // Оригиналом считаем самый старый: его предлагаем оставить.
                copies.sort_by(|a, b| (a.mtime, a.path.len(), &a.path).cmp(&(b.mtime, b.path.len(), &b.path)));
                out.push(Group { size: len, copies });
            }
        }
        before += size;
        step(before, total);
    }
    out.sort_by_key(|g: &Group| std::cmp::Reverse(g.size * (g.copies.len() as u64 - 1)));
    Ok(out)
}

fn same(c: &Copy, len: u64) -> bool {
    std::fs::symlink_metadata(&c.path)
        .is_ok_and(|m| m.is_file() && (m.ino(), m.len(), m.mtime(), m.mtime_nsec()) == (c.ino, len, c.mtime, c.nsec))
}

/// Что из выбранного можно убрать: файлы не менялись после сравнения и хотя бы одна копия остаётся.
pub fn removable(groups: &[Group], chosen: &[String]) -> Result<Vec<(Copy, u64)>, Msg> {
    let mut out = Vec::new();
    for g in groups {
        let (go, stay): (Vec<&Copy>, Vec<&Copy>) = g.copies.iter().partition(|c| chosen.contains(&c.path));
        if go.is_empty() {
            continue;
        }
        if !stay.iter().any(|c| same(c, g.size)) {
            return Err("dupes.keep_one".into());
        }
        out.extend(go.into_iter().filter(|c| same(c, g.size)).map(|c| (c.clone(), g.size)));
    }
    Ok(out)
}
