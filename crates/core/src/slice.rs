//! Из чего состоит один цвет полоски: самые крупные папки и файлы выбранных видов.
use crate::kind::{self, FILE_KINDS, KINDS};
use crate::tree::*;
use serde::Serialize;
use std::collections::BinaryHeap;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Piece {
    pub path: String,
    /// Сколько в этой папке занимают именно выбранные виды.
    pub size: u64,
    pub mtime: u32,
    pub dir: bool,
    /// Мелкие файлы, лежащие прямо в папке, без вложенных папок.
    pub loose: bool,
}

/// Крупнейшее по убыванию и общий размер всего выбранного. `single`: отдельные файлы вместо папок.
pub fn pieces(t: &Tree, home: &str, kinds: &[String], max: usize, single: bool) -> (Vec<Piece>, u64) {
    if t.nodes.is_empty() {
        return (vec![], 0);
    }
    let on = |k: &str| kinds.iter().any(|x| x == k);
    let files: [bool; KINDS] = std::array::from_fn(|i| on(FILE_KINDS[i]));
    let role = |i: u32| {
        let n = &t.nodes[i as usize];
        let up = if n.parent == NONE { 0 } else { t.nodes[n.parent as usize].flags };
        kind::role(t.name(i), n.flags, up)
    };
    // Доля выбранных видов среди мелких файлов самой папки: считается так же, как в `kind::breakdown`.
    let own = |n: &Node| {
        let parts: u64 = n.mix.iter().map(|&m| m as u64).sum();
        if parts == 0 {
            return if files[0] { n.own } else { 0 };
        }
        let mine: u64 = n.mix.iter().zip(files).filter(|x| x.1).map(|x| *x.0 as u64).sum();
        (n.own as u128 * mine as u128 / parts as u128) as u64
    };
    let mut sum = vec![0u64; t.nodes.len()];
    let mut order = vec![0u32];
    let mut at = 0;
    while at < order.len() {
        let i = order[at];
        at += 1;
        let n = &t.nodes[i as usize];
        sum[i as usize] = if !n.is_dir() {
            if files[n.mix[0] as usize % KINDS] { n.size } else { 0 }
        } else if let Some(r) = role(i).filter(|_| i != 0) {
            if on(r) { n.size } else { 0 }
        } else {
            order.extend(t.children(i));
            own(n)
        };
    }
    // Родитель в списке всегда раньше детей, поэтому обратный проход складывает снизу вверх.
    for &i in order.iter().skip(1).rev() {
        sum[t.nodes[i as usize].parent as usize] += sum[i as usize];
    }
    let total = sum[0];
    if single {
        // Содержимое медиатек и пакетов программ в порядок обхода не попало: их файлы по одному не показываем.
        let mut v: Vec<u32> = order.into_iter().filter(|&i| !t.nodes[i as usize].is_dir() && sum[i as usize] > 0).collect();
        v.sort_unstable_by_key(|&i| std::cmp::Reverse(t.nodes[i as usize].size));
        v.truncate(max);
        let piece = |i: u32| {
            let n = &t.nodes[i as usize];
            Piece { path: t.path(i), size: n.size, mtime: n.mtime, dir: false, loose: false }
        };
        return (v.into_iter().map(piece).collect(), total);
    }
    let least = (total / 1000).max(BIG);
    let mut heap = BinaryHeap::from([(total, 0u32, false)]);
    let mut out = Vec::new();
    while let Some((size, i, loose)) = heap.pop() {
        if out.len() >= max || size < least {
            break;
        }
        let n = &t.nodes[i as usize];
        let path = t.path(i);
        // Папку называем целиком, если почти вся она из выбранного и не слишком общая.
        let container = path == "/"
            || home == path
            || home.starts_with(&format!("{path}/"))
            || matches!(path.strip_prefix(home), Some("/Library" | "/Library/Application Support" | "/Library/Caches"));
        let whole = !container
            && size as f64 >= n.size as f64 * 0.7
            && (size <= total / 10 || kind::is_repo(t, i));
        if loose || !n.is_dir() || role(i).is_some() || whole {
            out.push(Piece { path, size, mtime: n.mtime, dir: n.is_dir(), loose });
            continue;
        }
        heap.extend(t.children(i).filter(|&c| sum[c as usize] >= least).map(|c| (sum[c as usize], c, false)));
        heap.push((own(n), i, true));
    }
    (out, total)
}
