//! Выгрузка в облако через папки, которые уже синхронизируют iCloud Drive и Google Диск.
//! Порядок: копия в папку облака → облако подтвердило каждый файл → оригинал в Корзину.
//! Пока подтверждения нет, оригинал остаётся на месте нетронутым.
use crate::clean;
use crate::msg::Msg;
use crate::tree::*;
use serde::Serialize;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// Папка, которую создаём в облаке.
pub const FOLDER: &str = "Space Safer";
const MAX_FILES: usize = 20_000;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Place {
    pub id: String,
    pub name: &'static str,
    pub account: Option<String>,
    pub root: String,
    /// Свободно в облаке. Google Диск этого не сообщает.
    pub free: Option<u64>,
    /// Почему облако сейчас не принимает файлы, его собственными словами.
    pub trouble: Option<String>,
}

pub fn places(home: &str) -> Vec<Place> {
    let mut v = Vec::new();
    let icloud = format!("{home}/Library/Mobile Documents/com~apple~CloudDocs");
    if Path::new(&icloud).is_dir() {
        v.push(Place { id: "icloud".into(), name: "iCloud Drive", account: None, trouble: trouble(&icloud), root: icloud, free: icloud_free() });
    }
    for e in std::fs::read_dir(format!("{home}/Library/CloudStorage")).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(account) = name.strip_prefix("GoogleDrive-") else { continue };
        // «Мой диск» назван на языке человека. Общие диски чужие, туда не выгружаем.
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(e.path())
            .into_iter().flatten().flatten().map(|d| d.path())
            .filter(|p| p.is_dir() && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')))
            .collect();
        dirs.sort();
        const MINE: &[&str] = &[
            "My Drive", "Мой диск", "Mi unidad", "Mon Drive", "Mon disque", "Meine Ablage", "Meu Drive", "O meu disco",
            "Il mio Drive", "マイドライブ", "내 드라이브", "我的云端硬盘", "我的雲端硬碟", "Drive'ım", "मेरी ड्राइव", "ملفاتي",
        ];
        let named = dirs.iter().find(|d| d.file_name().is_some_and(|n| MINE.contains(&n.to_string_lossy().as_ref())));
        // Незнакомое название годится, только если выбирать не из чего.
        let Some(root) = named.or(if dirs.len() == 1 { dirs.first() } else { None }) else { continue };
        v.push(Place {
            id: name.clone(),
            name: "Google Drive",
            account: Some(account.to_string()),
            trouble: trouble(&root.to_string_lossy()),
            root: root.to_string_lossy().into_owned(),
            free: None,
        });
    }
    v
}

fn icloud_free() -> Option<u64> {
    let o = std::process::Command::new("/usr/bin/brctl").arg("quota").output().ok()?;
    String::from_utf8_lossy(&o.stdout).split_whitespace().next()?.parse().ok()
}

/// Что не стоит отдавать облаку: программы, медиатеки и куски репозиториев. Второй ответ: внутри есть репозиторий
/// или зависимости, поэтому папка поедет одним архивом.
pub fn check_source(t: &Tree, path: &str, home: &str) -> Result<(u32, bool), Msg> {
    clean::check_path(path, home)?;
    let rel = path.strip_prefix(home).unwrap_or(path);
    if rel.starts_with("/Library/") || rel.starts_with("/.") {
        return Err("cloud.not_personal".into());
    }
    let id = t.find(path).ok_or("err.gone")?;
    let mut up = t.nodes[id as usize].parent;
    while up != NONE && up != 0 {
        if crate::kind::is_repo(t, up) {
            return Err("cloud.part".into());
        }
        up = t.nodes[up as usize].parent;
    }
    let mut pack = false;
    let mut stack = vec![id];
    while let Some(i) = stack.pop() {
        let name = t.name(i);
        if t.nodes[i as usize].is_dir() {
            if crate::kind::is_repo(t, i) || name == "node_modules" {
                pack = true;
                continue;
            }
            if [".app", ".photoslibrary", ".sparsebundle", ".musiclibrary"].iter().any(|e| name.ends_with(e)) {
                return Err("cloud.package".into());
            }
            stack.extend(t.children(i));
        }
    }
    Ok((id, pack))
}

/// Ссылки и десятки тысяч файлов облако папкой не примет, а архивом примет.
pub fn needs_pack(path: &str) -> Result<bool, Msg> {
    match walk(Path::new(path)) {
        Ok(_) => Ok(false),
        Err(e) if matches!(e.code, "cloud.links" | "cloud.many") => Ok(true),
        Err(e) => Err(e),
    }
}

/// Что облако говорит о файле.
#[derive(Debug, Clone, PartialEq)]
pub enum Sent {
    /// Ещё в пути, доля отправленного, если известна.
    Waiting(f64),
    Done,
    Failed(String),
}

/// Спрашивает macOS: одни и те же признаки работают и для iCloud, и для Google Диска.
pub fn ask(path: &Path) -> Sent {
    use objc2_foundation::*;
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    let flag = |key: &NSURLResourceKey| {
        let mut v = None;
        unsafe { url.getResourceValue_forKey_error(&mut v, key) }.ok()?;
        v?.downcast::<NSNumber>().ok().map(|n| n.as_f64())
    };
    unsafe {
        let mut e = None;
        if url.getResourceValue_forKey_error(&mut e, NSURLUbiquitousItemUploadingErrorKey).is_ok()
            && let Some(e) = e.and_then(|e| e.downcast::<NSError>().ok())
        {
            return Sent::Failed(e.localizedDescription().to_string());
        }
        let on = |k| flag(k).is_some_and(|v| v != 0.0);
        if on(NSURLIsUbiquitousItemKey) && on(NSURLUbiquitousItemIsUploadedKey) && !on(NSURLUbiquitousItemIsUploadingKey) {
            return Sent::Done;
        }
        #[allow(deprecated)]
        Sent::Waiting(flag(NSURLUbiquitousItemPercentUploadedKey).unwrap_or(0.0).clamp(0.0, 100.0) / 100.0)
    }
}

/// Пауза, вход или сеть: об этом облако сообщает на своей корневой папке, а не на файлах.
pub fn trouble(root: &str) -> Option<String> {
    use objc2_foundation::*;
    let url = NSURL::fileURLWithPath(&NSString::from_str(root));
    let mut e = None;
    unsafe { url.getResourceValue_forKey_error(&mut e, NSURLUbiquitousItemUploadingErrorKey) }.ok()?;
    let e = e?.downcast::<NSError>().ok()?;
    Some(e.localizedFailureReason().unwrap_or_else(|| e.localizedDescription()).to_string())
}

/// Убирает локальную копию файла, который уже в облаке.
pub fn release(path: &Path) -> bool {
    use objc2_foundation::*;
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    NSFileManager::defaultManager().evictUbiquitousItemAtURL_error(&url).is_ok()
}

#[derive(Serialize, Debug, Clone, Default, PartialEq)]
pub struct Progress {
    pub stage: &'static str,
    pub sent: u64,
    pub total: u64,
    pub files: usize,
    pub files_done: usize,
    /// Почему отправка стоит.
    pub note: Option<String>,
    /// Связи нет, ждём её.
    pub offline: bool,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Moved {
    pub to: String,
    pub size: u64,
    /// Копия в облаке больше не занимает место на диске.
    pub released: bool,
    /// Номер в Google Диске, по нему файл можно вернуть.
    pub id: Option<String>,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct File {
    pub rel: PathBuf,
    pub len: u64,
    ino: u64,
    pub mtime: (i64, i64),
}

pub(crate) fn walk(src: &Path) -> Result<(Vec<PathBuf>, Vec<File>), Msg> {
    let (mut dirs, mut files) = (vec![], vec![]);
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        // join с пустым путём добавил бы к файлу косую черту.
        let full = if rel.as_os_str().is_empty() { src.to_path_buf() } else { src.join(&rel) };
        let m = std::fs::symlink_metadata(&full).map_err(Msg::os)?;
        if m.is_dir() {
            for e in std::fs::read_dir(&full).map_err(Msg::os)? {
                let name = e.map_err(Msg::os)?.file_name();
                if name != ".DS_Store" {
                    stack.push(rel.join(name));
                }
            }
            dirs.push(rel);
        } else if m.is_file() {
            files.push(File { rel, len: m.len(), ino: m.ino(), mtime: (m.mtime(), m.mtime_nsec()) });
        } else {
            return Err("cloud.links".into()); // ссылки облака не сохраняют
        }
        if files.len() > MAX_FILES {
            return Err("cloud.many".into());
        }
    }
    files.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok((dirs, files))
}

/// Свободное имя: чужие файлы в облаке не перезаписываем.
fn vacant(dir: &Path, name: &str) -> PathBuf {
    let (stem, ext) = match name.strip_suffix(".tar.gz").map(|s| (s, "tar.gz")).or(name.rsplit_once('.')) {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    let mut n = 1;
    loop {
        let p = dir.join(if n == 1 { name.to_string() } else { format!("{stem} {n}{ext}") });
        if std::fs::symlink_metadata(&p).is_err() {
            return p;
        }
        n += 1;
    }
}

/// `ask` и `pause` подменяются в тестах.
pub fn send(
    src: &str,
    root: &str,
    ask: impl Fn(&Path) -> Sent,
    pause: impl Fn(),
    cancelled: impl Fn() -> bool,
    mut step: impl FnMut(&Progress),
) -> Result<Moved, Msg> {
    let src = Path::new(src);
    let name = src.file_name().ok_or("err.path")?.to_string_lossy().into_owned();
    let (dirs, files) = walk(src)?;
    let total: u64 = files.iter().map(|f| f.len).sum();
    if files.is_empty() {
        return Err("cloud.empty".into());
    }
    let base = Path::new(root).join(FOLDER);
    std::fs::create_dir_all(&base).map_err(Msg::os)?;
    let to = vacant(&base, &name);
    let at = |rel: &Path| if rel.as_os_str().is_empty() { to.clone() } else { to.join(rel) };
    let mut p = Progress { stage: "copy", total, files: files.len(), ..Default::default() };
    step(&p);
    let result = (|| {
        for d in &dirs {
            std::fs::create_dir_all(at(d)).map_err(Msg::os)?;
        }
        for f in &files {
            if cancelled() {
                return Err(Msg::new("cloud.cancelled"));
            }
            let from = if f.rel.as_os_str().is_empty() { src.to_path_buf() } else { src.join(&f.rel) };
            // На том же диске это мгновенный клон, места он не занимает.
            let n = std::fs::copy(&from, at(&f.rel)).map_err(Msg::os)?;
            if n != f.len {
                return Err(Msg::new("cloud.changed"));
            }
        }
        p.stage = "send";
        // Одного ответа мало: сразу после записи признак бывает ещё от прошлого состояния.
        let mut yes = vec![0u8; files.len()];
        loop {
            if cancelled() {
                return Err(Msg::new("cloud.cancelled"));
            }
            let mut partial = 0.0;
            for (f, y) in files.iter().zip(yes.iter_mut()).filter(|x| *x.1 < 2) {
                match ask(&at(&f.rel)) {
                    Sent::Done => {
                        *y += 1;
                        partial += if *y < 2 { f.len as f64 } else { 0.0 };
                    }
                    Sent::Waiting(part) => {
                        *y = 0;
                        partial += f.len as f64 * part;
                    }
                    Sent::Failed(text) => return Err(Msg::os(text)),
                }
            }
            p.files_done = yes.iter().filter(|y| **y >= 2).count();
            let done: u64 = files.iter().zip(&yes).filter(|x| *x.1 >= 2).map(|x| x.0.len).sum();
            p.sent = (done + partial as u64).clamp(p.sent, total);
            step(&p);
            if p.files_done == files.len() {
                // Пока файлы отправлялись, оригинал могли изменить: тогда в облаке старая версия.
                return if walk(src)?.1 == files { Ok(()) } else { Err(Msg::new("cloud.changed")) };
            }
            pause();
        }
    })();
    if let Err(e) = result {
        // Незаконченную копию создали мы, оригинал на месте.
        let _ = clean::erase(&to.to_string_lossy());
        return Err(e);
    }
    Ok(Moved { to: to.to_string_lossy().into_owned(), size: total, released: false, id: None })
}

/// Доля файла, которая уже на этом Mac. Просит облако скачать его, если он ещё там.
pub fn bring(path: &Path) -> Result<f64, Msg> {
    use objc2_foundation::*;
    let m = std::fs::metadata(path).map_err(|_| "cloud.lost")?;
    // Выгруженный файл помечен, его содержимого на диске нет.
    const DATALESS: u32 = 0x4000_0000;
    if std::os::macos::fs::MetadataExt::st_flags(&m) & DATALESS == 0 {
        return Ok(1.0);
    }
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    NSFileManager::defaultManager().startDownloadingUbiquitousItemAtURL_error(&url).map_err(|e| Msg::os(e.localizedDescription()))?;
    let mut v = None;
    #[allow(deprecated)]
    let _ = unsafe { url.getResourceValue_forKey_error(&mut v, NSURLUbiquitousItemPercentDownloadedKey) };
    let part = v.and_then(|v| v.downcast::<NSNumber>().ok()).map_or(0.0, |n| n.as_f64() / 100.0);
    Ok(part.clamp(0.0, 0.99))
}

/// Освобождает место, которое занимает копия в папке облака.
pub fn release_all(to: &str) -> bool {
    let p = Path::new(to);
    match walk(p) {
        Ok((_, files)) => files
            .iter()
            .map(|f| release(&if f.rel.as_os_str().is_empty() { p.to_path_buf() } else { p.join(&f.rel) }))
            .fold(true, |a, b| a && b),
        Err(_) => false,
    }
}
