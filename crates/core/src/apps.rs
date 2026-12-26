//! Установленные приложения и то, что они оставляют после себя.
use crate::clean;
use crate::msg::Msg;
use crate::tree::*;
use serde::Serialize;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

/// Приложение на диске.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct App {
    pub path: String,
    pub name: String,
    pub id: String,
    pub size: u64,
    /// Данные вне самого приложения.
    pub data: u64,
    pub mtime: u32,
}

/// Файл или папка, связанные с приложением.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Piece {
    pub path: String,
    pub size: u64,
    /// Данные человека: по умолчанию остаются.
    pub data: bool,
}

/// Все .app из папок приложений, не глубже одной вложенной папки.
pub fn bundles(t: &Tree, home: &str) -> Vec<u32> {
    let mut out = Vec::new();
    for root in ["/Applications".to_string(), format!("{home}/Applications")] {
        let Some(id) = t.find(&root) else { continue };
        for c in t.children(id).filter(|&c| t.nodes[c as usize].is_dir()) {
            if t.name(c).ends_with(".app") {
                out.push(c);
            } else {
                out.extend(t.children(c).filter(|&k| t.nodes[k as usize].is_dir() && t.name(k).ends_with(".app")));
            }
        }
    }
    out
}

fn valid(id: &str) -> bool {
    id.contains('.') && id.len() > 4 && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// Приложения Apple и папки, общие для нескольких программ, не трогаем.
pub fn removable(id: &str) -> bool {
    valid(id) && !id.starts_with("com.apple.") && id != "app.spacesafer.desktop"
}

/// Остатки ищем по точному идентификатору. Папку в Application Support многие называют просто именем,
/// поэтому берём и её, но только если имя не занято другим приложением. `others` — остальные приложения.
pub fn pieces(home: &str, id: &str, name: &str, others: &[(String, String)]) -> Vec<(String, bool)> {
    if !valid(id) || others.iter().any(|o| o.0 == id) {
        return vec![];
    }
    let lib = |p: &str| format!("{home}/Library/{p}");
    let mut v = vec![
        (lib(&format!("Caches/{id}")), false),
        (lib(&format!("Logs/{id}")), false),
        (lib(&format!("HTTPStorages/{id}")), false),
        (lib(&format!("HTTPStorages/{id}.binarycookies")), false),
        (lib(&format!("Cookies/{id}.binarycookies")), false),
        (lib(&format!("WebKit/{id}")), false),
        (lib(&format!("Saved Application State/{id}.savedState")), false),
        (lib(&format!("Application Scripts/{id}")), false),
        (lib(&format!("LaunchAgents/{id}.plist")), false),
        (lib(&format!("Preferences/{id}.plist")), false),
        (lib(&format!("Application Support/{id}")), true),
        (lib(&format!("Containers/{id}")), true),
    ];
    let plain = !name.is_empty() && !name.contains('/') && !name.starts_with('.');
    // Имя вроде «Google» общее для целого семейства программ.
    let taken = others.iter().any(|o| {
        let vendor = o.0.split('.').nth(1).unwrap_or("");
        o.1.eq_ignore_ascii_case(name) || o.1.to_lowercase().starts_with(&format!("{} ", name.to_lowercase())) || vendor.eq_ignore_ascii_case(name)
    });
    if plain && !taken && name != id {
        v.push((lib(&format!("Caches/{name}")), false));
        v.push((lib(&format!("Logs/{name}")), false));
        v.push((lib(&format!("Application Support/{name}")), true));
    }
    v
}

/// Какие остатки действительно есть на диске и сколько они занимают.
pub fn existing(t: &Tree, list: Vec<(String, bool)>) -> Vec<Piece> {
    list.into_iter()
        .filter_map(|(path, data)| {
            let m = std::fs::symlink_metadata(&path).ok()?;
            if m.is_symlink() {
                return None;
            }
            let size = t.find(&path).map_or(m.blocks() * 512, |i| t.nodes[i as usize].size);
            Some(Piece { path, size, data })
        })
        .collect()
}

/// Можно ли удалить сам .app: он лежит в папке приложений, это тот же объект и не ссылка.
pub fn check_app(path: &str, home: &str, ino: u64) -> Result<(), Msg> {
    let p = Path::new(path);
    let user = format!("{home}/Applications");
    let ok = path.ends_with(".app")
        && !path.contains("/../")
        && [Path::new("/Applications"), Path::new(&user)].iter().any(|r| {
            p.strip_prefix(r).is_ok_and(|rel| (1..=2).contains(&rel.components().count()))
        });
    if !ok {
        return Err("err.protected".into());
    }
    let parent = p.parent().ok_or("err.path")?;
    let real = parent.canonicalize().map_err(|_| "err.gone")?;
    let root = Path::new(home).canonicalize().map_err(Msg::os)?;
    if real != parent && !real.starts_with(root.join("Applications")) {
        return Err("err.symlink".into());
    }
    clean::same_object(path, ino)
}
