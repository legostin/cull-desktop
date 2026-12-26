//! Что выросло и стоит ли об этом сказать.
use crate::kind;
use crate::tree::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Папки от этого размера запоминаются для сравнения.
pub const KEEP: u64 = 100 * BIG;

/// Рост меньше этого не считается резким при любых условиях.
pub const FLOOR: u64 = 300_000_000;

/// Когда рост папки считается резким.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct Rule {
    pub gb: f64,
    pub percent: u32,
    /// Нужны оба условия или хватит одного.
    pub both: bool,
    pub hours: i64,
}
impl Default for Rule {
    fn default() -> Rule {
        Rule { gb: 5.0, percent: 20, both: true, hours: 24 }
    }
}
impl Rule {
    pub fn tidy(mut self) -> Rule {
        self.gb = if self.gb.is_finite() { self.gb.clamp(0.3, 10_000.0) } else { 5.0 };
        self.percent = self.percent.min(10_000);
        self.hours = self.hours.clamp(1, 31 * 24);
        self
    }
    pub fn bytes(&self) -> u64 {
        (self.gb * 1e9) as u64
    }
    /// Меньший рост точно не сработает.
    pub fn least(&self) -> u64 {
        if self.both { self.bytes().max(FLOOR) } else { FLOOR }
    }
    pub fn fires(&self, before: u64, now: u64) -> bool {
        let d = now.saturating_sub(before);
        let size = d >= self.bytes();
        let share = d as f64 * 100.0 >= before as f64 * self.percent as f64;
        d >= FLOOR && if self.both { size && share } else { size || share }
    }
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Growth {
    pub path: String,
    pub before: u64,
    pub now: u64,
    pub repo: bool,
    /// Главные причины роста внутри: путь относительно папки, прибавка, роль.
    pub causes: Vec<Cause>,
}
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Cause {
    pub name: String,
    pub size: u64,
    pub kind: Option<&'static str>,
}

/// Дальше внутрь не идём: содержимое таких папок человеку ничего не скажет.
fn unit(t: &Tree, id: u32) -> Option<&'static str> {
    let n = &t.nodes[id as usize];
    let p = if n.parent == NONE { 0 } else { t.nodes[n.parent as usize].flags };
    kind::role(t.name(id), n.flags, p).filter(|r| *r != "cache")
}

/// Крупные папки с размерами: это и есть точка сравнения. Исключения запоминаются при любом размере.
pub fn snapshot(t: &Tree, also: &[String]) -> Vec<(String, u64)> {
    let mut v = Vec::new();
    if t.nodes.is_empty() {
        return v;
    }
    let mut stack = vec![0u32];
    while let Some(i) = stack.pop() {
        v.push((t.path(i), t.nodes[i as usize].size));
        if unit(t, i).is_none() {
            stack.extend(t.children(i).filter(|&c| {
                let n = &t.nodes[c as usize];
                n.is_dir() && n.size >= KEEP
            }));
        }
    }
    let have: HashSet<&str> = v.iter().map(|x| x.0.as_str()).collect();
    let more: Vec<_> = also
        .iter()
        .filter(|p| !have.contains(p.as_str()))
        .filter_map(|p| t.find(p).map(|i| (p.clone(), t.nodes[i as usize].size)))
        .collect();
    v.extend(more);
    v
}

/// Спускается от корня туда, где рост сосредоточен, и называет самую узкую папку,
/// которая его объясняет: репозиторий, папку проектов, кеш приложения.
/// Рост папок из `quiet` не считается нигде, в том числе в папках над ними.
pub fn compare(t: &Tree, before: &[(String, u64)], home: &str, min: u64, quiet: &[String]) -> Vec<Growth> {
    if t.nodes.is_empty() || before.is_empty() {
        return vec![];
    }
    let old: HashMap<&str, u64> = before.iter().map(|(p, s)| (p.as_str(), *s)).collect();
    let was = |id: u32| old.get(t.path(id).as_str()).copied().unwrap_or(0);
    // Сколько роста вычесть у каждой папки над исключением.
    let mut hush: HashMap<u32, u64> = HashMap::new();
    for p in quiet {
        let nested = quiet.iter().any(|q| q != p && p.starts_with(&format!("{}/", q.trim_end_matches('/'))));
        let Some(id) = t.find(p).filter(|_| !nested) else { continue };
        let d = t.nodes[id as usize].size.saturating_sub(was(id));
        *hush.entry(id).or_default() = u64::MAX;
        let mut up = t.nodes[id as usize].parent;
        while up != NONE {
            let e = hush.entry(up).or_default();
            *e = e.saturating_add(d);
            up = t.nodes[up as usize].parent;
        }
    }
    let delta = |id: u32| {
        let d = t.nodes[id as usize].size.saturating_sub(was(id));
        d.saturating_sub(hush.get(&id).copied().unwrap_or(0))
    };
    let grown = |id: u32, min: u64| {
        let mut v: Vec<(u32, u64)> = t
            .children(id)
            .filter(|&c| t.nodes[c as usize].is_dir() && t.nodes[c as usize].size >= min)
            .map(|c| (c, delta(c)))
            .filter(|x| x.1 >= min)
            .collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.1));
        v
    };
    let depth = |id: u32| t.path(id).strip_prefix(home).map(|r| r.matches('/').count());
    let mut out = Vec::new();
    let mut stack = vec![0u32];
    while let Some(i) = stack.pop() {
        let path = t.path(i);
        // Домашняя папка, Library и всё выше — просто вместилища, про них говорить бесполезно.
        let container = home.starts_with(&path)
            || (depth(i).is_none() && path.matches('/').count() < 3)
            || ["/Library", "/Library/Application Support", "/Library/Caches"]
                .iter()
                .any(|l| path == format!("{home}{l}"));
        let kids = grown(i, min);
        if container {
            stack.extend(kids.iter().map(|k| k.0));
            continue;
        }
        let d = delta(i);
        if d < min {
            continue;
        }
        let stop = kind::is_repo(t, i) || unit(t, i).is_some();
        if !stop {
            if let Some(&(c, cd)) = kids.first() {
                // Сборку и зависимости вне репозитория приписываем самому проекту.
                if cd * 5 >= d * 4 && unit(t, c).is_none() {
                    stack.push(c);
                    continue;
                }
            }
        }
        let mut causes = Vec::new();
        let mut look: Vec<(u32, u64)> = grown(i, (d / 10).max(KEEP));
        while let Some((c, cd)) = look.pop() {
            let role = unit(t, c);
            let deeper = if role.is_none() && !kind::is_repo(t, c) { grown(c, (d / 10).max(KEEP)) } else { vec![] };
            match deeper.first() {
                Some(f) if f.1 * 5 >= cd * 4 => look.push(*f),
                _ => causes.push(Cause {
                    name: t.path(c)[path.len()..].trim_start_matches('/').to_string(),
                    size: cd,
                    kind: role,
                }),
            }
        }
        causes.sort_by_key(|c| std::cmp::Reverse(c.size));
        causes.truncate(3);
        let n = &t.nodes[i as usize];
        out.push(Growth { repo: kind::is_repo(t, i), before: was(i), now: n.size, path, causes });
    }
    out.sort_by_key(|g| std::cmp::Reverse(g.now - g.before));
    out
}

/// Что уменьшилось или исчезло. Называем самую узкую папку, которая это объясняет.
pub fn shrunk(t: &Tree, before: &[(String, u64)], home: &str, min: u64) -> Vec<Growth> {
    let mut v: Vec<(&str, u64, u64)> = before
        .iter()
        .map(|(p, s)| (p.as_str(), *s, t.find(p).map_or(0, |i| t.nodes[i as usize].size)))
        .filter(|x| x.1.saturating_sub(x.2) >= min)
        .collect();
    v.sort_by_key(|x| (x.0.matches('/').count(), x.0));
    let lost = |x: &(&str, u64, u64)| x.1 - x.2;
    let inside = |a: &str, b: &str| a.strip_prefix(b.trim_end_matches('/')).is_some_and(|r| r.starts_with('/') && r.len() > 1);
    let mut out: Vec<Growth> = Vec::new();
    for x in &v {
        let container = home.starts_with(x.0) || x.0 == format!("{home}/Library") || x.0.matches('/').count() < 2;
        let narrower = v.iter().any(|y| inside(y.0, x.0) && lost(y) as f64 >= lost(x) as f64 * 0.8);
        if !container && !narrower && !out.iter().any(|o| inside(x.0, &o.path)) {
            out.push(Growth { path: x.0.into(), before: x.1, now: x.2, repo: false, causes: vec![] });
        }
    }
    out.sort_by_key(|g| std::cmp::Reverse(g.before - g.now));
    out
}
