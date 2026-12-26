//! Есть ли у файла или папки копия в другом месте: git, облако, Time Machine. Только чтение.
use crate::git;
use crate::msg::Msg;
use objc2_foundation::{NSArray, NSDate, NSDictionary, NSFileManager, NSString, NSURL};
use serde::Serialize;
use std::sync::Mutex;

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Копия точно есть.
    Yes,
    /// Скорее всего можно получить снова, но никто не обещал.
    Maybe,
    /// Удаление здесь удалит и там.
    Sync,
    No,
}

#[derive(Serialize, Clone, Debug)]
pub struct Copies {
    pub level: Level,
    pub list: Vec<Msg>,
}

/// Выгруженное и возвращённое: где лежит копия и когда вернули.
pub struct Kept {
    pub path: String,
    pub since: i64,
    pub at: String,
}

/// `newest`: самое свежее изменение внутри.
pub fn of(path: &str, home: &str, newest: i64, kept: &[Kept]) -> Copies {
    let mut list = Vec::new();
    if git::on_server(path, home) {
        list.push("copy.git".into());
    }
    if let Some(k) = kept.iter().find(|k| k.path == path && newest <= k.since + 60) {
        // Папку облака видно на диске, а файл, отправленный прямо через интернет, проверить нечем.
        if !k.at.starts_with('/') || std::path::Path::new(&k.at).exists() {
            list.push(Msg::new("copy.cloud").with("ts", k.since));
        }
    }
    if let Some(at) = backup().filter(|at| newest < *at && !excluded(path)) {
        list.push(Msg::new("copy.tm").with("ts", at));
    }
    if !list.is_empty() {
        return Copies { level: Level::Yes, list };
    }
    if synced(path) {
        return Copies { level: Level::Sync, list: vec!["copy.sync".into()] };
    }
    match origin(path) {
        Some(host) => Copies { level: Level::Maybe, list: vec![Msg::new("copy.web").with("host", host)] },
        None => Copies { level: Level::No, list: vec!["copy.none".into()] },
    }
}

fn synced(path: &str) -> bool {
    NSFileManager::defaultManager().isUbiquitousItemAtURL(&NSURL::fileURLWithPath(&NSString::from_str(path)))
}

/// Когда Time Machine закончила последнюю копию. Ответ помним десять минут.
fn backup() -> Option<i64> {
    static LAST: Mutex<Option<(i64, Option<i64>)>> = Mutex::new(None);
    let mut l = LAST.lock().unwrap();
    if let Some((ts, v)) = *l && crate::now() - ts < 600 {
        return v;
    }
    let v = last_backup("/Library/Preferences/com.apple.TimeMachine.plist");
    *l = Some((crate::now(), v));
    v
}

pub fn last_backup(plist: &str) -> Option<i64> {
    // Типы значений проверяются при чтении.
    #[allow(deprecated)]
    let d = unsafe { NSDictionary::<NSString>::dictionaryWithContentsOfFile(&NSString::from_str(plist)) }?;
    let places = d.objectForKey(&NSString::from_str("Destinations"))?.downcast::<NSArray>().ok()?;
    let mut last = None;
    for p in places.iter() {
        let Ok(p) = p.downcast::<NSDictionary>() else { continue };
        let key = NSString::from_str("SnapshotDates");
        // SAFETY: ключи словаря из plist всегда строки.
        let p: &NSDictionary<NSString> = unsafe { p.cast_unchecked() };
        let Some(Ok(dates)) = p.objectForKey(&key).map(|x| x.downcast::<NSArray>()) else { continue };
        for x in dates.iter() {
            if let Ok(x) = x.downcast::<NSDate>() {
                last = last.max(Some(x.timeIntervalSince1970() as i64));
            }
        }
    }
    last
}

fn excluded(path: &str) -> bool {
    let o = std::process::Command::new("/usr/bin/tmutil").args(["isexcluded", path]).output();
    // Не ответила — копию не обещаем.
    !o.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).starts_with("[Included]"))
}

/// Откуда скачан файл: macOS записывает адрес рядом с ним.
fn origin(path: &str) -> Option<String> {
    use std::ffi::CString;
    let (p, name) = (CString::new(path).ok()?, c"com.apple.metadata:kMDItemWhereFroms");
    let mut b = vec![0u8; 4096];
    let n = unsafe { libc::getxattr(p.as_ptr(), name.as_ptr(), b.as_mut_ptr().cast(), b.len(), 0, libc::XATTR_NOFOLLOW) };
    let s = String::from_utf8_lossy(b.get(..usize::try_from(n).ok()?)?).into_owned();
    let rest = &s[s.find("://")? + 3..];
    let host: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')).collect();
    (host.contains('.')).then_some(host)
}
