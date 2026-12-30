//! Поиск по имени на всём диске. Папки и файлы от мегабайта уже лежат в дереве, поэтому находятся сразу.
//! Мелкие ищет сама файловая система по своему каталогу: содержимое файлов при этом не читается.
use crate::sys;
use crate::tree::*;
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;

#[derive(Serialize, Clone, Debug)]
pub struct Hit {
    pub path: String,
    pub size: u64,
    pub mtime: u32,
    pub dir: bool,
}
#[derive(Serialize, Default, Debug)]
pub struct Found {
    pub hits: Vec<Hit>,
    /// Сколько нашлось всего: в список попадает только самое крупное.
    pub total: usize,
}

/// Одно и то же имя на диске бывает записано по-разному: «й» одним знаком или двумя.
fn plain(s: &str) -> String {
    if s.is_ascii() { s.to_ascii_lowercase() } else { s.nfc().collect::<String>().to_lowercase() }
}
pub fn words(q: &str) -> Vec<String> {
    plain(q).split_whitespace().map(Into::into).collect()
}
fn fits(name: &str, words: &[String], buf: &mut Vec<u8>) -> bool {
    if name.is_ascii() {
        // Имён миллионы, поэтому обычные сравниваем без новой строки на каждое.
        buf.clear();
        buf.extend(name.bytes().map(|b| b.to_ascii_lowercase()));
        let low = std::str::from_utf8(buf).unwrap_or("");
        return words.iter().all(|w| low.contains(w.as_str()));
    }
    let low = plain(name);
    words.iter().all(|w| low.contains(w.as_str()))
}

pub fn tree(t: &Tree, q: &str, max: usize) -> Found {
    let words = words(q);
    if words.is_empty() || t.nodes.is_empty() {
        return Found::default();
    }
    let n = t.nodes.len();
    let part = n.div_ceil(8);
    let mut ids: Vec<u32> = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..n).step_by(part).map(|from| {
            let words = &words;
            s.spawn(move || {
                let mut buf = Vec::new();
                (from.max(1)..(from + part).min(n))
                    .filter(|&i| !t.nodes[i].has(F_DEAD) && fits(t.name(i as u32), words, &mut buf))
                    .map(|i| i as u32)
                    .collect::<Vec<_>>()
            })
        }).collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap_or_default()).collect()
    });
    let total = ids.len();
    ids.sort_unstable_by_key(|&i| std::cmp::Reverse(t.nodes[i as usize].size));
    ids.truncate(max);
    let hits = ids.into_iter().map(|i| {
        let n = &t.nodes[i as usize];
        Hit { path: t.path(i), size: n.size, mtime: n.mtime, dir: n.is_dir() }
    }).collect();
    Found { hits, total }
}

/// Мелкие файлы, которых в дереве нет. `skip`: папки, куда без разрешения не заглядываем.
pub fn small(mount: &str, q: &str, max: usize, skip: impl Fn(&str) -> bool, mut tell: impl FnMut(&Hit), stop: impl Fn() -> bool) -> std::io::Result<Found> {
    let words = words(q);
    // Файловой системе отдаём самое длинное слово, остальные проверяем сами.
    let Some(main) = words.iter().max_by_key(|w| w.len()) else { return Ok(Found::default()) };
    let mut f = Found::default();
    let mut seen = std::collections::HashSet::new();
    let mut buf = Vec::new();
    sys::find_names(mount, main, |path| {
        let path = user_path(&path).to_string();
        let name = path.rsplit('/').next().unwrap_or("");
        if !fits(name, &words, &mut buf) || skip(&path) || !seen.insert(path.clone()) {
            return !stop();
        }
        use std::os::unix::fs::MetadataExt;
        if let Ok(m) = std::fs::symlink_metadata(&path) {
            let size = m.blocks() * 512;
            if m.is_file() && size < BIG {
                f.total += 1;
                if f.hits.len() < max {
                    let hit = Hit { path, size, mtime: m.mtime().max(0) as u32, dir: false };
                    tell(&hit);
                    f.hits.push(hit);
                }
            }
        }
        // Больше списка никто читать не станет, а диск работал бы зря.
        f.hits.len() < max && !stop()
    }, &stop)?;
    Ok(f)
}
