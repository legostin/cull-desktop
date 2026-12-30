//! Старые снимки и записи экрана. Они мелкие, и в дереве их почти нет, поэтому папку читаем отдельно.
use crate::junk::{Item, Kind, Level};
use crate::msg::Msg;
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

const DAYS: i64 = 30;

/// Снимкам macOS ставит метку, по ней они узнаются под любым именем.
fn marked(p: &Path) -> bool {
    let Ok(c) = CString::new(p.as_os_str().as_bytes()) else { return false };
    // SAFETY: строки живут до конца вызова, буфер не передаём: нужен только размер метки.
    unsafe { libc::getxattr(c.as_ptr(), c"com.apple.metadata:kMDItemIsScreenCapture".as_ptr(), std::ptr::null_mut(), 0, 0, libc::XATTR_NOFOLLOW) > 0 }
}

/// `dirs`: куда macOS сохраняет снимки. `records`: как она называет записи экрана на разных языках.
pub fn find(dirs: &[String], home: &str, records: &[String], now: i64) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    for d in dirs.iter().filter(|d| d.starts_with(&format!("{home}/"))) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let Some(name) = e.file_name().to_str().map(String::from) else { continue };
            let Some(m) = e.metadata().ok().filter(|m| m.is_file()) else { continue };
            let size = m.blocks() * 512;
            // Без размера на диске: файл есть только в облаке, удалять здесь нечего.
            if name.starts_with('.') || size == 0 || now - m.mtime() < DAYS * 86_400 {
                continue;
            }
            let video = matches!(name.rsplit('.').next(), Some("mov" | "mp4"));
            if !marked(&e.path()) && !(video && records.iter().any(|r| name.starts_with(r.as_str()))) {
                continue;
            }
            let path = format!("{d}/{name}");
            if out.iter().any(|i| i.path == path) {
                continue;
            }
            out.push(Item {
                path, title: name, kind: Kind::Capture, size, mtime: m.mtime().max(0) as u32, level: Level::Review,
                what: Msg::new(if video { "what.recording" } else { "what.screenshot" }), why: vec!["why.capture".into()],
                branch: None, picked: false, done: false, young: false, busy: None, ino: m.ino(),
            });
        }
    }
    out
}
