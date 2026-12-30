//! Модели Ollama. Модель это маленький список и большие файлы, а файлы бывают общими у нескольких моделей,
//! поэтому удаляем так же, как сама Ollama: список и только те файлы, которые больше никому не нужны.
use crate::junk::{Item, Kind, Level, MIN};
use crate::msg::Msg;
use crate::sys;
use std::collections::{HashMap, HashSet};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

const KEY: &str = "ollama:";

struct Model {
    /// Путь списка внутри manifests: registry.ollama.ai/library/llama3/latest.
    rel: String,
    mtime: u32,
    blobs: HashSet<String>,
}

/// Файл с содержимым. Имя приходит из чужого списка, поэтому принимаем только «sha256:» и 64 знака.
fn blob(digest: &str) -> Option<String> {
    let hex = digest.strip_prefix("sha256:")?;
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("sha256-{hex}"))
}

/// Все модели. Ошибка: хотя бы один список не прочитался, и чьи файлы лишние, сказать нельзя.
fn models(root: &Path) -> Result<Vec<Model>, Msg> {
    let base = root.join("manifests");
    let mut stack: Vec<PathBuf> = vec![base.clone()];
    let mut out = Vec::new();
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).map_err(Msg::os)? {
            let e = e.map_err(Msg::os)?;
            let kind = e.file_type().map_err(Msg::os)?;
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if kind.is_dir() {
                stack.push(e.path());
                continue;
            }
            let text = std::fs::read(e.path()).map_err(Msg::os)?;
            let v: serde_json::Value = serde_json::from_slice(&text).map_err(Msg::os)?;
            let layers = v["layers"].as_array().ok_or("err.ollama")?;
            let mut blobs = HashSet::new();
            for l in layers.iter().chain([&v["config"]]) {
                blobs.insert(l["digest"].as_str().and_then(blob).ok_or("err.ollama")?);
            }
            let rel = e.path().strip_prefix(&base).map_err(Msg::os)?.to_string_lossy().into_owned();
            out.push(Model { rel, mtime: e.metadata().map_or(0, |m| m.mtime().max(0) as u32), blobs });
        }
    }
    Ok(out)
}

/// Файлы модели, которые больше никому не нужны.
fn own(all: &[Model], rel: &str) -> Vec<String> {
    let mut users: HashMap<&str, usize> = HashMap::new();
    all.iter().flat_map(|m| &m.blobs).for_each(|b| *users.entry(b).or_default() += 1);
    all.iter().filter(|m| m.rel == rel).flat_map(|m| &m.blobs).filter(|b| users[b.as_str()] == 1).cloned().collect()
}

/// «registry.ollama.ai/library/llama3/latest» человек знает как «llama3:latest».
fn name(rel: &str) -> String {
    let s = rel.strip_prefix("registry.ollama.ai/").unwrap_or(rel);
    let s = s.strip_prefix("library/").unwrap_or(s);
    s.rsplit_once('/').map_or(s.into(), |(a, b)| format!("{a}:{b}"))
}

pub fn find(home: &str) -> Vec<Item> {
    let root = Path::new(home).join(".ollama/models");
    let Ok(all) = models(&root) else { return vec![] };
    all.iter().filter_map(|m| {
        let size: u64 = own(&all, &m.rel).iter().filter_map(|b| std::fs::symlink_metadata(root.join("blobs").join(b)).ok()).map(|x| x.blocks() * 512).sum();
        let title = name(&m.rel);
        (size >= MIN).then(|| Item {
            path: format!("{KEY}{}", m.rel), what: Msg::new("what.model").with("name", &title), title, kind: Kind::Model, size, mtime: m.mtime,
            level: Level::Review, why: vec!["why.model".into()], branch: None, picked: false, done: false, young: false, busy: None, ino: 0,
        })
    }).collect()
}

pub fn remove(path: &str, home: &str) -> Result<(), Msg> {
    let rel = path.strip_prefix(KEY).ok_or("err.path")?;
    let root = Path::new(home).join(".ollama/models");
    // Папку с моделями могли заменить ссылкой на другой диск: туда не идём.
    let real = root.canonicalize().map_err(|_| "err.gone")?;
    if real != Path::new(home).canonicalize().map_err(Msg::os)?.join(".ollama/models") {
        return Err("err.symlink".into());
    }
    // Списки читаем заново: за это время могла появиться модель с теми же файлами.
    let all = models(&root)?;
    if !all.iter().any(|m| m.rel == rel) {
        return Err("err.gone".into());
    }
    let blobs: Vec<PathBuf> = own(&all, rel).iter().map(|b| root.join("blobs").join(b)).collect();
    let open = sys::open_files();
    if let Some(u) = open.iter().find(|u| blobs.iter().any(|b| Path::new(&u.path) == b)) {
        return Err(Msg::new("err.open").with("name", &u.name));
    }
    // Сначала список: если дальше что-то помешает, останутся лишние файлы, а не сломанная модель.
    std::fs::remove_file(root.join("manifests").join(rel)).map_err(Msg::os)?;
    for b in blobs {
        match std::fs::remove_file(b) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(Msg::os(e)),
            _ => {}
        }
    }
    Ok(())
}
