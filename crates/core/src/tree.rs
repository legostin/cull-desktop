//! Компактное дерево диска. Каталоги и крупные файлы — узлы, мелкие файлы — суммой в каталоге.
use crate::kind::{self, KINDS};
use crate::sys;
use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;

pub const NONE: u32 = u32::MAX;
/// Файлы от этого размера получают собственный узел.
pub const BIG: u64 = 1 << 20;

pub const F_DIR: u16 = 1;
pub const F_DEAD: u16 = 2;
pub const F_DENIED: u16 = 4;
pub const F_GITFILE: u16 = 8;
pub const F_PKGJSON: u16 = 16;
pub const F_CARGO: u16 = 32;
pub const F_PYVENV: u16 = 64;
pub const F_CACHETAG: u16 = 128;
pub const F_PODFILE: u16 = 256;
pub const F_GRADLE: u16 = 512;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug)]
pub struct Node {
    /// Занято на диске вместе со всем содержимым.
    pub size: u64,
    /// Сумма мелких файлов прямо в этом каталоге.
    pub own: u64,
    pub ino: u64,
    pub parent: u32,
    pub first: u32,
    pub next: u32,
    pub files: u32,
    pub own_files: u32,
    /// Самое свежее изменение внутри.
    pub mtime: u32,
    pub name_off: u32,
    pub name_len: u16,
    pub flags: u16,
    /// Каталог: доли видов содержимого среди мелких файлов, 255 — всё. Файл: вид в первом байте.
    pub mix: [u8; KINDS],
}

impl Node {
    pub fn new(parent: u32, flags: u16) -> Self {
        Node {
            size: 0,
            own: 0,
            ino: 0,
            parent,
            first: NONE,
            next: NONE,
            files: 0,
            own_files: 0,
            mtime: 0,
            name_off: 0,
            name_len: 0,
            flags,
            mix: [0; KINDS],
        }
    }
    pub fn is_dir(&self) -> bool {
        self.flags & F_DIR != 0
    }
    pub fn has(&self, f: u16) -> bool {
        self.flags & f != 0
    }
}

#[derive(Default)]
pub struct Tree {
    pub root_path: String,
    pub nodes: Vec<Node>,
    pub names: Vec<u8>,
    /// Файлы с общими данными (жёсткие ссылки, клоны APFS): ключ -> каталог, где файл уже посчитан.
    pub links: HashMap<u64, u32>,
    pub dead: usize,
}

/// Содержимое одного каталога, прочитанное с диска.
#[derive(Default)]
pub struct Listing {
    pub flags: u16,
    pub mtime: u32,
    pub small: u64,
    pub small_files: u32,
    pub entries: Vec<Entry>,
    /// Мелкие файлы с общими данными: ключ, размер, вид.
    pub linked: Vec<(u64, u64, u8)>,
    pub mix: [u64; KINDS],
}
pub struct Entry {
    pub name: String,
    pub dir: bool,
    pub size: u64,
    pub mtime: u32,
    pub ino: u64,
    pub shared: Option<u64>,
}

impl Tree {
    pub fn name(&self, id: u32) -> &str {
        let n = &self.nodes[id as usize];
        let s = n.name_off as usize;
        std::str::from_utf8(&self.names[s..s + n.name_len as usize]).unwrap_or("")
    }

    pub fn set_name(&mut self, id: u32, name: &str) {
        let off = self.names.len() as u32;
        self.names.extend_from_slice(name.as_bytes());
        let n = &mut self.nodes[id as usize];
        n.name_off = off;
        n.name_len = name.len() as u16;
    }

    pub fn children(&self, id: u32) -> impl Iterator<Item = u32> + '_ {
        let mut cur = self.nodes[id as usize].first;
        std::iter::from_fn(move || {
            if cur == NONE {
                return None;
            }
            let r = cur;
            cur = self.nodes[cur as usize].next;
            Some(r)
        })
    }

    pub fn child(&self, id: u32, name: &str) -> Option<u32> {
        self.children(id).find(|&c| self.name(c) == name)
    }

    /// Путь так, как его видит пользователь: без служебного префикса тома данных.
    pub fn path(&self, id: u32) -> String {
        let mut parts = Vec::new();
        let mut cur = id;
        while cur != 0 {
            parts.push(self.name(cur));
            cur = self.nodes[cur as usize].parent;
        }
        let mut s = user_path(&self.root_path).trim_end_matches('/').to_string();
        for p in parts.iter().rev() {
            s.push('/');
            s.push_str(p);
        }
        if s.is_empty() { "/".into() } else { s }
    }

    pub fn find(&self, path: &str) -> Option<u32> {
        if self.nodes.is_empty() {
            return None;
        }
        let root = user_path(&self.root_path).trim_end_matches('/');
        let rest = user_path(path).strip_prefix(root)?;
        if !rest.is_empty() && !rest.starts_with('/') {
            return None;
        }
        rest.split('/').filter(|p| !p.is_empty()).try_fold(0, |id, p| self.child(id, p))
    }

    /// Считает суммы снизу вверх. Работает потому, что у ребёнка номер всегда больше, чем у родителя.
    pub fn link_and_sum(&mut self) {
        for i in (1..self.nodes.len()).rev() {
            let n = self.nodes[i];
            let p = &mut self.nodes[n.parent as usize];
            debug_assert!((n.parent as usize) < i);
            p.size += n.size;
            p.files += n.files;
            p.mtime = p.mtime.max(n.mtime);
            let first = p.first;
            p.first = i as u32;
            self.nodes[i].next = first;
        }
    }

    fn bubble(&mut self, from: u32, dsize: i64, dfiles: i64, mtime: u32) {
        let mut cur = from;
        while cur != NONE {
            let n = &mut self.nodes[cur as usize];
            n.size = n.size.saturating_add_signed(dsize);
            n.files = (n.files as i64 + dfiles).max(0) as u32;
            n.mtime = n.mtime.max(mtime);
            cur = n.parent;
        }
    }

    fn kill(&mut self, id: u32) {
        let mut stack = vec![id];
        while let Some(i) = stack.pop() {
            stack.extend(self.children(i));
            let n = &mut self.nodes[i as usize];
            n.flags |= F_DEAD;
            n.first = NONE;
            self.dead += 1;
        }
    }

    fn graft(&mut self, parent: u32, name: &str, sub: Tree) -> u32 {
        let base = self.nodes.len() as u32;
        let nbase = self.names.len() as u32;
        self.names.extend_from_slice(&sub.names);
        let shift = |x: u32| if x == NONE { NONE } else { x + base };
        for mut n in sub.nodes {
            n.parent = shift(n.parent);
            n.first = shift(n.first);
            n.next = shift(n.next);
            n.name_off += nbase;
            self.nodes.push(n);
        }
        // Посчитанное в других местах обход сюда не включил, поэтому всё остальное теперь числится здесь.
        for (key, d) in sub.links {
            self.links.insert(key, d + base);
        }
        self.nodes[base as usize].parent = parent;
        self.set_name(base, name);
        base
    }

    /// Живой каталог, которому засчитаны общие данные. Если их ещё никто не заявлял, а файл,
    /// с которого сняли клон, лежит в известной папке, то он там и посчитан как обычный.
    fn owner(&self, key: u64) -> Option<u32> {
        if let Some(&o) = self.links.get(&key) {
            return (!self.nodes[o as usize].has(F_DEAD)).then_some(o);
        }
        if key & sys::CLONE == 0 {
            return None;
        }
        let file = sys::path_of(&self.root_path, key & !sys::CLONE)?;
        self.find(user_path(&file).rsplit_once('/')?.0).filter(|&d| self.nodes[d as usize].is_dir())
    }

    /// Общие данные уже посчитаны вне каталога `except`.
    pub fn counted(&self, key: u64, except: Option<u32>) -> bool {
        let Some(mut i) = self.owner(key) else { return false };
        while i != NONE {
            if Some(i) == except {
                return false;
            }
            i = self.nodes[i as usize].parent;
        }
        true
    }

    /// Засчитывает общие данные этому каталогу, если он ещё нигде не посчитан.
    fn claim(&mut self, key: u64, dir: u32) -> bool {
        let owner = self.owner(key).unwrap_or(dir);
        self.links.insert(key, owner);
        owner == dir
    }

    /// Обновляет один каталог по свежему содержимому. `fresh` — уже просканированные новые подкаталоги.
    pub fn refresh(&mut self, id: u32, list: Listing, mut fresh: HashMap<String, Tree>) {
        if self.nodes[id as usize].flags & (F_DEAD | F_DIR) != F_DIR {
            return;
        }
        let old = self.nodes[id as usize];
        let mut before: HashMap<String, u32> =
            self.children(id).map(|c| (self.name(c).to_string(), c)).collect();
        let mut kids = Vec::with_capacity(list.entries.len());
        let (mut own, mut own_files) = (list.small, list.small_files);
        let mut seen = std::collections::HashSet::new();
        let mut mix = list.mix;
        for (key, size, k) in list.linked {
            own_files += 1;
            if seen.insert(key) && self.claim(key, id) {
                own += size;
                mix[k as usize] += size;
            }
        }
        for e in list.entries {
            let known = before
                .get(&e.name)
                .copied()
                .filter(|&c| self.nodes[c as usize].is_dir() == e.dir);
            if e.dir {
                if let Some(sub) = fresh.remove(&e.name) {
                    let g = self.graft(id, &e.name, sub);
                    self.nodes[g as usize].ino = e.ino;
                    kids.push(g);
                } else if let Some(c) = known {
                    before.remove(&e.name);
                    kids.push(c);
                }
                continue;
            }
            let counted = e.shared.is_none_or(|key| seen.insert(key) && self.claim(key, id));
            let size = if counted { e.size } else { 0 };
            let c = known.unwrap_or_else(|| {
                self.nodes.push(Node::new(id, 0));
                let c = self.nodes.len() as u32 - 1;
                self.set_name(c, &e.name);
                c
            });
            if known.is_some() {
                before.remove(&e.name);
            }
            let n = &mut self.nodes[c as usize];
            (n.size, n.files, n.mtime, n.ino) = (size, 1, e.mtime, e.ino);
            n.mix[0] = kind::of(&e.name);
            kids.push(c);
        }
        for c in before.into_values() {
            self.kill(c);
        }
        let mut next = NONE;
        let (mut size, mut files, mut mtime) = (own, own_files, list.mtime);
        for &c in kids.iter().rev() {
            let n = &mut self.nodes[c as usize];
            n.next = next;
            next = c;
            size += n.size;
            files += n.files;
            mtime = mtime.max(n.mtime);
        }
        let n = &mut self.nodes[id as usize];
        n.first = next;
        n.own = own;
        n.own_files = own_files;
        n.mix = kind::pack(&mix);
        n.flags = list.flags | F_DIR;
        self.bubble(id, size as i64 - old.size as i64, files as i64 - old.files as i64, mtime);
    }

    /// Выбрасывает удалённые узлы, когда их накопилось много.
    pub fn compact(&mut self) {
        if self.dead < 50_000 || self.dead * 4 < self.nodes.len() {
            return;
        }
        let mut map = vec![NONE; self.nodes.len()];
        let mut out = Tree { root_path: self.root_path.clone(), ..Default::default() };
        let mut stack = vec![0u32];
        while let Some(i) = stack.pop() {
            let mut n = self.nodes[i as usize];
            let id = out.nodes.len() as u32;
            map[i as usize] = id;
            if n.parent != NONE {
                n.parent = map[n.parent as usize];
                n.next = out.nodes[n.parent as usize].first;
                out.nodes[n.parent as usize].first = id;
            }
            n.first = NONE;
            out.nodes.push(n);
            out.set_name(id, self.name(i));
            stack.extend(self.children(i));
        }
        out.links = self
            .links
            .iter()
            .filter_map(|(&k, &v)| (map[v as usize] != NONE).then(|| (k, map[v as usize])))
            .collect();
        *self = out;
    }

    // ---- снимок на диске ----

    pub fn save(&self, file: &std::path::Path, event_id: u64, ts: i64) -> std::io::Result<()> {
        use std::io::Write;
        let tmp = file.with_extension("tmp");
        let mut w = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(&tmp)?);
        let links: Vec<u64> =
            self.links.iter().flat_map(|(&k, &v)| [k, v as u64]).collect();
        let head = [
            MAGIC,
            event_id,
            ts as u64,
            self.root_path.len() as u64,
            self.nodes.len() as u64,
            self.names.len() as u64,
            links.len() as u64,
            self.dead as u64,
        ];
        w.write_all(bytemuck::cast_slice(&head))?;
        w.write_all(self.root_path.as_bytes())?;
        w.write_all(bytemuck::cast_slice(&self.nodes))?;
        w.write_all(&self.names)?;
        w.write_all(bytemuck::cast_slice(&links))?;
        w.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        std::fs::rename(tmp, file)
    }

    pub fn load(file: &std::path::Path) -> std::io::Result<(Tree, u64, i64)> {
        use std::io::Read;
        let bad = || std::io::Error::from(std::io::ErrorKind::InvalidData);
        let mut f = std::fs::File::open(file)?;
        let len = f.metadata()?.len();
        let mut head = [0u64; 8];
        f.read_exact(bytemuck::cast_slice_mut(&mut head))?;
        let [magic, event, ts, root_len, nodes, names, links, dead] = head;
        let expect = [
            Some(64),
            Some(root_len),
            nodes.checked_mul(size_of::<Node>() as u64),
            Some(names),
            links.checked_mul(8),
        ]
        .into_iter()
        .try_fold(0u64, |a, b| a.checked_add(b?));
        if magic != MAGIC || expect != Some(len) || nodes == 0 {
            return Err(bad());
        }
        let mut root = vec![0u8; root_len as usize];
        f.read_exact(&mut root)?;
        let mut t = Tree {
            root_path: String::from_utf8(root).map_err(|_| bad())?,
            nodes: vec![Node::zeroed(); nodes as usize],
            names: vec![0; names as usize],
            links: HashMap::new(),
            dead: dead as usize,
        };
        f.read_exact(bytemuck::cast_slice_mut(&mut t.nodes))?;
        f.read_exact(&mut t.names)?;
        let mut l = vec![0u64; links as usize];
        f.read_exact(bytemuck::cast_slice_mut(&mut l))?;
        t.links = l.chunks_exact(2).map(|p| (p[0], p[1] as u32)).collect();
        // Повреждённый снимок не должен ронять приложение.
        let ok = |x: u32| x == NONE || (x as u64) < nodes;
        let fine = t.nodes.iter().all(|n| {
            ok(n.parent)
                && ok(n.first)
                && ok(n.next)
                && n.name_off as u64 + n.name_len as u64 <= names
        }) && t.links.values().all(|&v| (v as u64) < nodes);
        if fine { Ok((t, event, ts as i64)) } else { Err(bad()) }
    }
}

const MAGIC: u64 = 0x5350_4346_0000_0003;
pub const DATA_VOLUME: &str = "/System/Volumes/Data";

pub fn user_path(p: &str) -> &str {
    match p.strip_prefix(DATA_VOLUME) {
        Some("") => "/",
        Some(r) if r.starts_with('/') => r,
        _ => p,
    }
}
