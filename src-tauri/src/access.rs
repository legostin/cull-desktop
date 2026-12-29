//! Доступ к закрытым папкам: по одной через обычный вопрос macOS или ко всему диску через Системные настройки.
//! Сам доступ выдаёт только человек. Программа готовит всё вокруг: своё место в «Программах»,
//! точные названия кнопок этой macOS, проверку результата и возвращение после перезапуска.
use crate::helper::bundle;
use crate::state::{App, Shared, rescan};
use safer_core::msg::Msg;
use safer_core::sys;
use serde::Serialize;
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::Ordering::*;
use std::time::{Duration, Instant};
use tauri::AppHandle;

/// Папки, про которые macOS умеет спрашивать отдельно.
const FOLDERS: [&str; 3] = ["Desktop", "Documents", "Downloads"];
const PRIVACY: &str =
    "/System/Library/ExtensionKit/Extensions/SecurityPrivacyExtension.appex/Contents/Resources/Localizable.loctable";

/// Видит ли этот процесс весь диск. В отладочной сборке ответ можно подменить файлом, чтобы пройти весь путь.
pub fn full(home: &str) -> bool {
    match std::env::var("SPACE_SAFER_ACCESS").ok().filter(|_| cfg!(debug_assertions)) {
        Some(f) => Path::new(&f).exists(),
        None => sys::has_full_disk_access(home),
    }
}

/// Какие папки не читать, чтобы не вызвать вопросов macOS без спроса.
pub fn skip(home: &str, full: bool, open: &[String]) -> HashSet<String> {
    if full {
        return HashSet::new();
    }
    let open: Vec<String> = open.iter().map(|f| format!("{home}/{f}")).collect();
    sys::protected_dirs(home).into_iter().filter(|p| !open.contains(p)).collect()
}

#[derive(Serialize)]
pub struct Folder {
    key: &'static str,
    name: String,
    path: String,
    open: bool,
}

/// Названия кнопок и разделов берём из самой macOS: они совпадут с экраном на любом языке и после обновлений.
#[derive(Serialize)]
pub struct Labels {
    section: String,
    folders: String,
    add: String,
    bypass: String,
    ok: String,
    turn_on: String,
    quit: String,
}

#[derive(Serialize)]
pub struct Access {
    full: bool,
    /// С macOS 27.3 список не принимает перетаскивание и нужен путь через «+».
    steps: bool,
    folders: Vec<Folder>,
    /// None: программа запущена не из .app, переносить нечего.
    placed: Option<bool>,
    replaces: bool,
    labels: Labels,
}

fn preferred() -> Vec<String> {
    let l = objc2_foundation::NSLocale::preferredLanguages();
    l.iter().map(|s| s.to_string()).collect()
}

/// «ru-KZ» → «ru», «zh-Hans-CN» → «zh_CN», «pt-BR» → «pt_BR».
fn table<'a>(d: &'a plist::Dictionary, langs: &[String]) -> Option<&'a plist::Dictionary> {
    for l in langs {
        let p: Vec<&str> = l.split('-').collect();
        let region = p.last().filter(|r| p.len() > 1 && r.len() == 2);
        let mut names = vec![];
        match (p[0], p.get(1).copied()) {
            ("zh", Some("Hant")) => names.push(if region == Some(&"HK") { "zh_HK".into() } else { "zh_TW".into() }),
            ("zh", _) => names.push("zh_CN".into()),
            _ => {}
        }
        if let Some(r) = region {
            names.push(format!("{}_{r}", p[0]));
        }
        names.push(p[0].to_string());
        if p[0] == "pt" {
            names.push("pt_BR".into());
        }
        if let Some(t) = names.iter().find_map(|n| d.get(n)).and_then(|v| v.as_dictionary()) {
            return Some(t);
        }
    }
    None
}

fn labels() -> Labels {
    let file = plist::Value::from_file(PRIVACY).ok();
    let all = file.as_ref().and_then(|v| v.as_dictionary());
    let own = all.and_then(|d| table(d, &preferred()));
    let en = all.and_then(|d| d.get("en")).and_then(|v| v.as_dictionary());
    let get = |key: &str, plain: &str| {
        let find = |t: Option<&plist::Dictionary>| t.and_then(|t| t.get(key)).and_then(|v| v.as_string()).map(String::from);
        find(own).or_else(|| find(en)).unwrap_or_else(|| plain.into())
    };
    Labels {
        section: get("ALL_FILES", "Full Disk Access"),
        folders: get("FILE_ACCESS_COMBINED", "Files & Folders"),
        add: get("APP_PICKER_ADD", "Add"),
        bypass: get("FDA_ASK_BYPASS", "Bypass System Protections"),
        ok: get("BYPASS_APPROVAL_OK", "OK"),
        turn_on: get("FDA_REVIEW_ALLOW", "Turn On Full Disk Access"),
        quit: get("ALL_FILES_FDA_WARNING_QUIT_NOW", "Quit Now"),
    }
}

fn shown_name(path: &str) -> String {
    use objc2_foundation::{NSFileManager, NSString};
    NSFileManager::defaultManager().displayNameAtPath(&NSString::from_str(path)).to_string()
}

fn placed(app: &Path, home: &str) -> bool {
    app.parent().is_some_and(|d| d == Path::new("/Applications") || d == Path::new(home).join("Applications"))
}

pub fn state(s: &App) -> Access {
    let open: Vec<String> = s.json("open_folders");
    let app = bundle();
    let folder = |key: &'static str| {
        let path = format!("{}/{key}", s.home);
        Folder { key, name: shown_name(&path), open: s.full_access.load(Acquire) || open.iter().any(|o| o == key), path }
    };
    Access {
        full: s.full_access.load(Acquire),
        steps: crate::helper::link_stops_short(),
        folders: FOLDERS.map(folder).into(),
        placed: app.as_deref().map(|a| placed(a, &s.home)),
        replaces: app.as_deref().is_some_and(|a| !placed(a, &s.home) && target(&s.home, a).exists()),
        labels: labels(),
    }
}

/// Видимых папок стало больше: старые размеры сравнивать не с чем, поэтому история папок начинается заново.
pub fn widen(app: &AppHandle, s: &Shared) {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap();
    let full = s.full_access.load(Acquire);
    s.engine.set_skip(skip(&s.home, full, &s.json::<Vec<String>>("open_folders")));
    {
        let h = s.history.lock().unwrap();
        let _ = h.forget_dirs();
        let _ = h.set("full_access", &(full as u8).to_string());
    }
    s.recent.lock().unwrap().clear();
    // Идущий обход новых папок уже не увидит: ждём его конца и читаем заново.
    while s.engine.scanning.load(Acquire) {
        std::thread::sleep(Duration::from_millis(200));
    }
    rescan(app, s);
}

/// Читает папку. Если macOS про неё ещё не спрашивала, она спросит сейчас, и чтение дождётся ответа.
pub fn allow(app: &AppHandle, s: &Shared, key: &str) -> Result<bool, Msg> {
    let key = FOLDERS.iter().find(|f| **f == key).ok_or("err.path")?;
    let read = std::fs::read_dir(Path::new(&s.home).join(key)).and_then(|mut d| d.next().transpose().map(|_| ()));
    if let Err(e) = read {
        return if e.kind() == std::io::ErrorKind::PermissionDenied { Ok(false) } else { Err(Msg::os(e)) };
    }
    let mut open: Vec<String> = s.json("open_folders");
    if !open.iter().any(|o| o == key) {
        open.push(key.to_string());
        s.store("open_folders", &open)?;
        let (app, s) = (app.clone(), s.clone());
        std::thread::spawn(move || widen(&app, &s));
    }
    Ok(true)
}

/// Общая папка программ, а если писать в неё нельзя, то личная.
fn target(home: &str, app: &Path) -> PathBuf {
    let name = app.file_name().map(OsString::from).unwrap_or_default();
    let all = std::ffi::CString::new("/Applications").unwrap();
    let writable = unsafe { libc::access(all.as_ptr(), libc::W_OK) } == 0;
    if writable { Path::new("/Applications").join(name) } else { Path::new(home).join("Applications").join(name) }
}

/// Копирует приложение в «Программы» и запускает его оттуда. Исходная копия остаётся на месте,
/// прежняя копия в «Программах» уходит в Корзину.
pub fn install(app: &AppHandle, s: &App) -> Result<(), Msg> {
    let from = bundle().ok_or("err.path")?;
    if placed(&from, &s.home) {
        return Ok(());
    }
    if s.cleaning.load(Acquire) || crate::offload::busy() {
        return Err("err.busy".into());
    }
    let to = target(&s.home, &from);
    place(&from, &to)?;
    let _ = s.history.lock().unwrap().set("moved", "1");
    let _ = s.engine.save();
    after_exit(&to, "access")?;
    app.exit(0);
    Ok(())
}

/// Прежние имена программы. Идентификатор у неё тот же, поэтому настройки, история и доступ к диску остаются.
const FORMER: &[&str] = &["Space Safer"];

fn former(app: &Path) -> bool {
    app.extension().is_some_and(|e| e == "app") && app.file_stem().is_some_and(|n| FORMER.iter().any(|f| n == *f))
}

/// Закрывает копию под прежним именем. Нужно до проверки на второй запуск: иначе вместо нас откроется она.
pub fn close_former() {
    use objc2_app_kit::NSRunningApplication;
    use objc2_foundation::{NSBundle, NSString};
    let Some(id) = NSBundle::mainBundle().bundleIdentifier() else { return };
    let old = || {
        let all = NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(&id.to_string()));
        all.iter()
            .filter(|a| a.processIdentifier() != std::process::id() as i32)
            .filter(|a| a.bundleURL().and_then(|u| u.path()).is_some_and(|p| former(Path::new(&p.to_string()))))
            .collect::<Vec<_>>()
    };
    let start = Instant::now();
    let running = old();
    running.iter().for_each(|a| {
        a.terminate();
    });
    let alive = |pid: i32| unsafe { libc::kill(pid, 0) } == 0;
    while running.iter().any(|a| alive(a.processIdentifier())) && start.elapsed() < Duration::from_secs(8) {
        if start.elapsed() > Duration::from_secs(5) {
            running.iter().for_each(|a| {
                a.forceTerminate();
            });
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Убирает прежнюю копию в Корзину и её автозапуск. true: автозапуск был включён.
/// С образа диска ничего не трогаем: новой программы в «Программах» ещё нет.
pub fn retire_former(home: &str, id: &str) -> bool {
    if !bundle().is_some_and(|b| placed(&b, home)) {
        return false;
    }
    let mut login = false;
    for name in FORMER {
        for dir in [PathBuf::from("/Applications"), Path::new(home).join("Applications")] {
            let app = dir.join(format!("{name}.app"));
            let same = plist::Value::from_file(app.join("Contents/Info.plist"))
                .is_ok_and(|v| v.as_dictionary().and_then(|d| d.get("CFBundleIdentifier")?.as_string()) == Some(id));
            if same && let Err(e) = safer_core::clean::trash(&app.to_string_lossy()) {
                eprintln!("прежняя копия осталась: {e:?}");
            }
        }
        login |= std::fs::remove_file(Path::new(home).join(format!("Library/LaunchAgents/{name}.plist"))).is_ok();
    }
    login
}

fn place(from: &Path, to: &Path) -> Result<(), Msg> {
    let dir = to.parent().ok_or("err.path")?;
    std::fs::create_dir_all(dir).map_err(Msg::os)?;
    // Сначала полная копия рядом: если копирование сорвётся, прежняя программа не пострадает.
    let new = dir.join(format!(".space-safer-{}.app", std::process::id()));
    let out = Command::new("/usr/bin/ditto").arg(from).arg(&new).output().map_err(Msg::os)?;
    let whole = out.status.success().then_some(()).ok_or_else(|| Msg::os(String::from_utf8_lossy(&out.stderr).trim()));
    let done = whole.and_then(|_| {
        if to.exists() {
            safer_core::clean::trash(&to.to_string_lossy())?;
        }
        std::fs::rename(&new, to).map_err(Msg::os)
    });
    if done.is_err() {
        let _ = std::fs::remove_dir_all(&new);
    }
    done
}

/// Открывает программу, когда этот процесс закончится: вторую копию macOS не запустит, пока жива первая.
fn after_exit(app: &Path, page: &str) -> Result<(), Msg> {
    Command::new("/bin/sh")
        .arg("-c")
        .arg("while kill -0 \"$1\" 2>/dev/null; do sleep 0.2; done; exec /usr/bin/open \"$2\" --args --page \"$3\"")
        .args(["sh", &std::process::id().to_string()])
        .arg(app)
        .arg(page)
        .stdin(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(Msg::os)
}

/// Перезапуск, после которого действует только что выданный доступ.
pub fn restart(app: &AppHandle, s: &App) -> Result<(), Msg> {
    if s.cleaning.load(Acquire) || crate::offload::busy() {
        return Err("err.busy".into());
    }
    let _ = s.engine.save();
    after_exit(&bundle().ok_or("err.path")?, "access")?;
    app.exit(0);
    Ok(())
}

/// Видит ли весь диск только что запущенный процесс программы. Работающему macOS может не открыть диск до перезапуска.
pub fn granted_to_new() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    Command::new(exe).arg("--probe").status().is_ok_and(|s| s.success())
}

/// Сторож на время инструкции: когда macOS закроет программу после выдачи доступа, откроет её снова.
/// Если доступа нет, значит, программу закрыл человек, и она остаётся закрытой.
pub fn watch_exit() -> Option<std::process::Child> {
    let exe = std::env::current_exe().ok()?;
    Command::new(exe).args(["--reopen", &std::process::id().to_string()]).stdin(Stdio::null()).spawn().ok()
}

/// Служебные запуски без окон. true: работа сделана, программу открывать не нужно.
pub fn service() -> bool {
    let args: Vec<String> = std::env::args().collect();
    let home = std::env::var("HOME").unwrap_or_default();
    match args.get(1).map(String::as_str) {
        Some("--probe") => std::process::exit(!full(&home) as i32),
        Some("--reopen") => {
            let Some(pid) = args.get(2).and_then(|p| p.parse::<i32>().ok()).filter(|p| *p > 1) else { return true };
            let start = Instant::now();
            while unsafe { libc::kill(pid, 0) } == 0 {
                if start.elapsed() > Duration::from_secs(1200) {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(300));
            }
            if granted_to_new()
                && let Some(app) = bundle()
            {
                let _ = Command::new("/usr/bin/open").arg(app).args(["--args", "--page", "access"]).status();
            }
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_follow_the_system_language() {
        let mut d = plist::Dictionary::new();
        for l in ["en", "ru", "zh_CN", "zh_TW", "pt_BR"] {
            let mut t = plist::Dictionary::new();
            t.insert("n".into(), l.into());
            d.insert(l.into(), t.into());
        }
        let pick = |l: &[&str]| {
            let l: Vec<String> = l.iter().map(|s| s.to_string()).collect();
            table(&d, &l).and_then(|t| t.get("n")).and_then(|v| v.as_string()).map(String::from)
        };
        assert_eq!(pick(&["ru-KZ", "kk-KZ"]).as_deref(), Some("ru"));
        assert_eq!(pick(&["kk-KZ", "zh-Hans-CN"]).as_deref(), Some("zh_CN"));
        assert_eq!(pick(&["zh-Hant-TW"]).as_deref(), Some("zh_TW"));
        assert_eq!(pick(&["pt"]).as_deref(), Some("pt_BR"));
        assert_eq!(pick(&["kk-KZ"]), None);
    }

    #[test]
    fn only_former_names_are_retired() {
        assert!(former(Path::new("/Applications/Space Safer.app")));
        assert!(!former(Path::new("/Applications/Space Safer")) && !former(Path::new("/Applications/Cull Desktop.app")));
        assert!(!FORMER.contains(&safer_core::NAME));
    }

    #[test]
    fn open_folders_are_read() {
        let s = skip("/Users/a", false, &["Downloads".into()]);
        assert!(!s.contains("/Users/a/Downloads") && s.contains("/Users/a/Documents"));
        assert!(skip("/Users/a", true, &[]).is_empty());
    }

    #[test]
    fn new_copy_replaces_old_one_only_when_whole() {
        let d = std::env::temp_dir().join(format!("safer-place-{}", std::process::id()));
        let (from, to) = (d.join("from/T.app"), d.join("apps/T.app"));
        std::fs::create_dir_all(from.join("Contents")).unwrap();
        std::fs::write(from.join("Contents/x"), "1").unwrap();
        place(&from, &to).unwrap();
        assert_eq!(std::fs::read_to_string(to.join("Contents/x")).unwrap(), "1");
        assert!(from.exists());
        assert!(place(&d.join("нет.app"), &to).is_err());
        assert!(to.exists() && std::fs::read_dir(d.join("apps")).unwrap().count() == 1);
        std::fs::remove_dir_all(d).unwrap();
    }
}
