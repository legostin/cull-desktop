//! Удаление. Каждый путь проверяется заново прямо перед действием.
use crate::git;
use crate::guard::{Guard, How, Refusal};
use crate::msg::Msg;
use crate::junk::{Item, Kind, Level};
use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path};

#[derive(Debug, Clone, serde::Serialize)]
pub struct Outcome {
    pub path: String,
    pub size: u64,
    pub error: Option<Msg>,
    /// Причины, с которыми человек вправе не согласиться и всё равно отправить в Корзину.
    pub soft: Vec<Msg>,
    /// Где лежит в Корзине и номер файла, чтобы вернуть именно его.
    #[serde(skip)]
    pub back: Option<(String, u64)>,
}

/// Папки, которые нельзя удалить целиком ни при каких условиях.
const KEEP: &[&str] = &[
    "Applications", "Desktop", "Documents", "Downloads", "Library", "Movies", "Music", "Pictures",
    "Public", ".Trash", ".ssh", ".gnupg", ".config", ".local", ".cargo", ".rustup", ".cache",
    ".aws", ".kube", ".claude", ".codex",
];

impl Outcome {
    pub fn new(path: &str, size: u64, done: Result<Option<(String, u64)>, Refusal>) -> Outcome {
        let (back, no) = match done {
            Ok(b) => (b, None),
            Err(e) => (None, Some(e)),
        };
        let (error, soft) = no.map(|r| (r.main, r.soft)).unzip();
        Outcome { path: path.into(), size, error, soft: soft.unwrap_or_default(), back }
    }
}

/// Насколько придирчиво смотреть на находку: кеши создаются заново, а с остальным осторожнее.
fn how(i: &Item) -> How {
    let no = How::default();
    match i.kind {
        // Журнал в проекте могли сохранить нарочно, поэтому он проверяется как обычный файл.
        Kind::Logs if i.log_file() => How::ALL,
        Kind::AppCache | Kind::DevCache | Kind::Logs => no,
        Kind::Model | Kind::Xcode | Kind::Worktree | Kind::Backup | Kind::AgentHistory => How { recent: true, ..no },
        Kind::Artifact => How { recent: true, near: true, repos: true, ..no },
        Kind::Download | Kind::BigFile | Kind::Capture | Kind::Dump => How::ALL,
        // Docker и симуляторы удаляют они сами, сюда их пути не попадают.
        Kind::Trash | Kind::Docker | Kind::Simulator | Kind::Vm => no,
    }
}

/// Можно ли вообще трогать этот путь.
pub fn check_path(path: &str, home: &str) -> Result<(), Msg> {
    let p = Path::new(path);
    if !p.is_absolute() || p.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir)) {
        return Err("err.path".into());
    }
    let rel = p.strip_prefix(home).map_err(|_| "err.outside_home")?;
    let parts: Vec<&str> = rel.iter().filter_map(|c| c.to_str()).collect();
    match parts.as_slice() {
        [] => return Err("err.protected".into()),
        [one] if KEEP.contains(one) => return Err("err.protected".into()),
        ["Library", _] => return Err("err.protected".into()),
        ["Library", "Keychains" | "Mobile Documents" | "CloudStorage" | "Photos", ..] => {
            return Err("err.protected".into());
        }
        _ => {}
    }
    if parts.contains(&".git") {
        return Err("err.inside_git".into());
    }
    // Ни один из родителей не должен быть ссылкой: иначе удалим не то, что показали.
    let parent = p.parent().ok_or("err.path")?;
    let real = parent.canonicalize().map_err(|_| "err.gone")?;
    let real_home = Path::new(home).canonicalize().map_err(|e| Msg::os(e))?;
    let expected = real_home.join(rel.parent().unwrap_or(Path::new("")));
    if real != expected {
        return Err("err.symlink".into());
    }
    Ok(())
}

/// Проверка находки перед удалением: тот же объект, и он всё ещё мусор.
pub fn check_item(i: &Item, home: &str) -> Result<(), Msg> {
    check_path(&i.path, home)?;
    if i.level == Level::Blocked {
        return Err(i.why.first().cloned().unwrap_or("err.protected".into()));
    }
    if let Some(app) = &i.busy {
        return Err(Msg::new("err.running").with("name", app));
    }
    same_object(&i.path, i.ino)?;
    let p = Path::new(&i.path);
    let parent = p.parent().unwrap_or(p);
    match i.kind {
        Kind::Artifact => {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if git::has_tracked(&parent.to_string_lossy(), name) {
                return Err("err.tracked".into());
            }
        }
        Kind::Logs | Kind::Dump if i.kind == Kind::Dump || i.log_file() => {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if git::has_tracked(&parent.to_string_lossy(), name) {
                return Err("err.tracked_file".into());
            }
        }
        Kind::Worktree => {
            let w = git::inspect(&i.path);
            if w.locked {
                return Err("wt.locked".into());
            }
            if i.level == Level::Safe && !w.clean() {
                return Err("err.changed".into());
            }
            // Человек соглашался потерять то, что видел в списке. Новое в этот список не входило.
            let risks = ["wt.dirty", "wt.ignored", "wt.ignored_more", "wt.detached", "wt.unpushed", "wt.stash", "wt.error"];
            if !i.why.is_empty() && w.describe().iter().any(|m| risks.contains(&m.code) && !i.why.contains(m)) {
                return Err("err.changed".into());
            }
            // Обещали убрать только законченное, поэтому и это проверяем заново.
            if i.done && !w.done() {
                return Err("err.changed".into());
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn same_object(path: &str, ino: u64) -> Result<(), Msg> {
    let m = std::fs::symlink_metadata(path).map_err(|_| "err.gone")?;
    if m.ino() != ino {
        return Err("err.replaced".into());
    }
    Ok(())
}

/// Переносит в Корзину средствами macOS: можно вернуть из Finder.
pub fn trash(path: &str) -> Result<Option<(String, u64)>, Msg> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    let ino = std::fs::symlink_metadata(path).map_err(|_| "err.gone")?.ino();
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    let mut to = None;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut to))
        .map_err(|e| Msg::os(e.localizedDescription()))?;
    Ok(to.and_then(|u| u.path()).map(|p| (p.to_string(), ino)))
}

/// Возвращает из Корзины на прежнее место. Ничего не перезаписывает.
pub fn restore(path: &str, back: &str, ino: u64) -> Result<(), Msg> {
    match std::fs::symlink_metadata(back) {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => return Err("journal.no_access".into()),
        Err(_) => return Err("journal.gone".into()),
        Ok(m) if m.ino() != ino => return Err("journal.gone".into()),
        Ok(_) => {}
    }
    if std::fs::symlink_metadata(path).is_ok() {
        return Err("journal.taken".into());
    }
    let parent = Path::new(path).parent().ok_or("err.path")?;
    std::fs::create_dir_all(parent).map_err(Msg::os)?;
    rename_new(Path::new(back), Path::new(path))
}

/// Обычный rename молча затёр бы пустую папку или файл, появившиеся в этот миг.
pub fn rename_new(from: &Path, to: &Path) -> Result<(), Msg> {
    use std::os::unix::ffi::OsStrExt;
    let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(Msg::os);
    let (from, to) = (c(from)?, c(to)?);
    let ok = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } == 0;
    if ok { Ok(()) } else {
        let e = std::io::Error::last_os_error();
        Err(if e.kind() == std::io::ErrorKind::PermissionDenied { "journal.no_access".into() } else { Msg::os(e) })
    }
}

/// Удаляет без возможности вернуть.
/// Что лежит в Корзине: имя и номер файла.
pub fn trash_entries(home: &str) -> Result<Vec<(String, u64)>, Msg> {
    let dir = format!("{home}/.Trash");
    let m = std::fs::symlink_metadata(&dir).map_err(|_| "trash.no_access")?;
    if !m.is_dir() {
        return Err("err.path".into());
    }
    let list = std::fs::read_dir(&dir).map_err(|_| "trash.no_access")?;
    Ok(list
        .flatten()
        .filter_map(|e| Some((e.file_name().into_string().ok()?, e.metadata().ok()?.ino())))
        .filter(|e| e.0 != ".DS_Store")
        .collect())
}

/// Стирает из Корзины только то, что человек видел в списке: попавшее туда позже остаётся.
/// Возвращает, сколько стереть не удалось.
pub fn empty_trash(home: &str, seen: &[(String, u64)]) -> Result<usize, Msg> {
    let now = trash_entries(home)?;
    Ok(now.iter().filter(|e| seen.contains(e) && erase(&format!("{home}/.Trash/{}", e.0)).is_err()).count())
}

pub fn erase(path: &str) -> Result<(), Msg> {
    let m = std::fs::symlink_metadata(path).map_err(|e| Msg::os(e))?;
    if !m.is_dir() {
        return std::fs::remove_file(path).map_err(|e| Msg::os(e));
    }
    // Кеш модулей Go и некоторые другие лежат с правами только на чтение.
    std::fs::remove_dir_all(path).or_else(|_| {
        make_writable(Path::new(path));
        std::fs::remove_dir_all(path).map_err(|e| Msg::os(e))
    })
}

fn make_writable(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let Ok(m) = std::fs::symlink_metadata(dir) else { return };
    if !m.is_dir() {
        return;
    }
    let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(m.mode() | 0o700));
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        make_writable(&e.path());
    }
}

/// Docker и симуляторы: их удаляет сама программа, и только навсегда.
fn direct(i: &Item, home: &str, forever: bool) -> Result<Option<(String, u64)>, Msg> {
    if i.level == Level::Blocked {
        return Err(i.why.first().cloned().unwrap_or("err.protected".into()));
    }
    if !forever {
        return Err("err.no_trash".into());
    }
    match i.kind {
        Kind::Docker => crate::docker::remove(&i.path, home)?,
        Kind::Simulator => crate::simulators::remove(&i.path)?,
        Kind::Model => crate::ollama::remove(&i.path, home)?,
        _ => return Err("err.path".into()),
    }
    Ok(None)
}

/// `sure`: причины, которые человек прочитал и принял, по путям. Стирая навсегда, их не учитываем.
/// `step` вызывается сразу после каждого объекта. Если он вернёт false, остальные остаются на месте.
pub fn clean(items: &[Item], guard: &Guard, forever: bool, sure: &HashMap<String, Vec<String>>, mut step: impl FnMut(usize, &Outcome) -> bool) -> Vec<Outcome> {
    let mut out: Vec<Outcome> = Vec::with_capacity(items.len());
    for (n, i) in items.iter().enumerate() {
        let inside = |o: &&Outcome| {
            o.error.is_none() && Path::new(&i.path).starts_with(&o.path)
        };
        let done = if out.iter().find(inside).is_some() {
            continue; // уже ушло вместе с родителем
        } else if i.direct() {
            direct(i, &guard.home, forever).map_err(Refusal::from)
        } else {
            check_item(i, &guard.home)
                .map_err(Refusal::from)
                .and_then(|_| if i.kind == Kind::Trash { Ok(()) } else {
                    guard.check(&i.path, how(i), sure.get(&i.path).filter(|_| !forever).map_or(&[], |v| v))
                })
                .and_then(|_| match (i.kind, forever) {
                    // То, что в Корзине, можно только стереть, и только по явной команде.
                    (Kind::Trash, false) => Err(Msg::from("err.in_trash").into()),
                    // Несохранённую работу стираем только через Корзину, чтобы её можно было вернуть.
                    (Kind::Worktree, true) if !git::inspect(&i.path).clean() => {
                        Err(Msg::from("err.only_trash").into())
                    }
                    (_, true) => {
                        let admin = (i.kind == Kind::Worktree)
                            .then(|| git::worktree_admin(&i.path)).flatten();
                        erase(&i.path)?;
                        forget_worktree(admin);
                        Ok(None)
                    }
                    (_, false) => Ok(trash(&i.path)?),
                })
        };
        let o = Outcome::new(&i.path, i.size, done);
        let on = step(n + 1, &o);
        out.push(o);
        if !on {
            break;
        }
    }
    out
}

/// Убирает запись о стёртом worktree из основного репозитория: ветка остаётся.
fn forget_worktree(admin: Option<String>) {
    let Some(repo) = admin.as_deref().and_then(|a| Path::new(a).ancestors().nth(2)) else { return };
    let _ = git::git(&repo.to_string_lossy(), &["worktree", "prune"]);
}
