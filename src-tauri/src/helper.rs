//! Подсказка рядом с Системными настройками: ведёт по шагам и замечает, когда доступ выдан.
//! До macOS 27.3 вместо шагов достаточно перетащить иконку приложения в список.
use crate::access;
use crate::state::Shared;
use core_foundation::base::{CFType, TCFType};
use core_foundation::dictionary::CFDictionary;
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use core_graphics::geometry::CGRect;
use core_graphics::window::{
    copy_window_info, kCGNullWindowID, kCGWindowBounds, kCGWindowLayer, kCGWindowListExcludeDesktopElements,
    kCGWindowListOptionOnScreenOnly, kCGWindowOwnerPID,
};
use objc2_app_kit::{NSRunningApplication, NSWindow, NSWindowButton};
use objc2_foundation::{NSProcessInfo, NSString};
use std::path::PathBuf;
use std::process::Child;
use std::sync::Mutex;
use std::sync::atomic::Ordering::*;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, LogicalPosition, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

/// Узкая карточка: помещается сбоку от настроек даже на экране ноутбука.
const W: f64 = 280.0;
const H: f64 = 336.0;
const GAP: f64 = 14.0;
/// Сторож, который откроет программу снова, если её закроет macOS.
static WATCH: Mutex<Option<Child>> = Mutex::new(None);
const PANE: &str = "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_AllFiles";

/// С macOS 27.3 Apple закрыла прямую дорогу: ссылка открывает только общую страницу, список не принимает
/// перетаскивание, а программы больше не появляются в нём сами после отказа в доступе.
pub fn link_stops_short() -> bool {
    let v = NSProcessInfo::processInfo().operatingSystemVersion();
    (v.majorVersion, v.minorVersion) >= (27, 3)
}

/// Папка .app, из которой мы запущены. В отладочной сборке её нет.
pub fn bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(PathBuf::from)
}

/// Что открыто поверх настроек. Содержимого чужих окон не видно, поэтому узнаём их по размеру.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Over {
    Nothing,
    /// Выбор программы после «+»: шириной с сами настройки.
    Picker,
    /// Высокий лист с тремя предупреждениями.
    Review,
    /// Короткий вопрос: про способ доступа или про перезапуск.
    Ask,
}

/// Окна Системных настроек на экране, в точках от левого верхнего угла.
fn settings_window() -> Option<(CGRect, Over)> {
    let apps = NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(
        "com.apple.systempreferences",
    ));
    let pid = apps.iter().next()?.processIdentifier() as i64;
    let list =
        copy_window_info(kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID)?;
    let mut all = Vec::new();
    for w in list.iter() {
        let d: CFDictionary<CFString, CFType> = unsafe { CFDictionary::wrap_under_get_rule(*w as _) };
        let get = |k| d.find(unsafe { CFString::wrap_under_get_rule(k) });
        let int = |k| get(k).and_then(|v| v.downcast::<CFNumber>()).and_then(|n| n.to_i64());
        // Слой 8: окно выбора программы, когда настройки впереди.
        if int(unsafe { kCGWindowOwnerPID }) != Some(pid) || !int(unsafe { kCGWindowLayer }).is_some_and(|l| (0..=8).contains(&l)) {
            continue;
        }
        let r = get(unsafe { kCGWindowBounds })
            .and_then(|b| b.downcast::<CFDictionary>())
            .and_then(|b| CGRect::from_dict_representation(&b));
        all.extend(r);
    }
    sort_out(&all)
}

fn sort_out(all: &[CGRect]) -> Option<(CGRect, Over)> {
    // Лист с предупреждениями выше самих настроек, но уже, поэтому сначала смотрим на ширину.
    let tallest = |min: f64| {
        let v = all.iter().enumerate().filter(|(_, r)| r.size.width >= min);
        v.max_by(|a, b| a.1.size.height.total_cmp(&b.1.size.height)).map(|(i, _)| i)
    };
    let main = tallest(640.0).or_else(|| tallest(300.0))?;
    let rest = || all.iter().enumerate().filter(|(i, _)| *i != main).map(|(_, r)| r.size);
    let over = if rest().any(|s| s.width >= 640.0 && s.height > 250.0) {
        Over::Picker
    } else if rest().any(|s| s.width >= 400.0 && s.height >= 480.0) {
        Over::Review
    } else if rest().any(|s| s.width >= 200.0 && s.height >= 120.0) {
        Over::Ask
    } else {
        Over::Nothing
    };
    Some((all[main], over))
}

/// Справа от настроек, а если там тесно, то слева. Когда тесно с обеих сторон, прижимаемся к краю экрана,
/// где места больше. `area`: часть экрана без строки меню и Dock.
fn beside(r: CGRect, area: (f64, f64, f64, f64)) -> (f64, f64) {
    let (left, top, right, bottom) = area;
    let (l, e) = (r.origin.x, r.origin.x + r.size.width);
    let x = if e + GAP + W <= right {
        e + GAP
    } else if l - GAP - W >= left {
        l - GAP - W
    } else if right - e >= l - left {
        right - W
    } else {
        left
    };
    // На уровне списка программ.
    let y = (r.origin.y + 90.0).min(bottom - H - GAP).max(top);
    (x, y)
}

/// Свободная часть того экрана, где стоят настройки.
fn area_of(w: &WebviewWindow, r: CGRect) -> (f64, f64, f64, f64) {
    let mid = (r.origin.x + r.size.width / 2.0, r.origin.y + 20.0);
    let all: Vec<_> = w
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| {
            let (k, a) = (m.scale_factor(), m.work_area());
            let (p, s) = (a.position.to_logical::<f64>(k), a.size.to_logical::<f64>(k));
            (p.x, p.y, p.x + s.width, p.y + s.height)
        })
        .collect();
    let holds = |a: &&(f64, f64, f64, f64)| mid.0 >= a.0 && mid.0 < a.2 && mid.1 >= a.1 - 40.0 && mid.1 < a.3 + 100.0;
    all.iter().find(holds).or(all.first()).copied().unwrap_or((0.0, 0.0, f64::MAX, f64::MAX))
}

pub fn open(app: &AppHandle) {
    let _ = std::process::Command::new("/usr/bin/open").arg(PANE).status();
    if bundle().is_none() {
        return;
    }
    stay_closed();
    *WATCH.lock().unwrap() = access::watch_exit();
    let a = app.clone();
    let _ = app.run_on_main_thread(move || {
        if a.get_webview_window("helper").is_some() {
            return;
        }
        let page = if link_stops_short() { "index.html#helper-steps" } else { "index.html#helper" };
        let made = WebviewWindowBuilder::new(&a, "helper", WebviewUrl::App(page.into()))
            .title(safer_core::NAME)
            .inner_size(W, H)
            .resizable(false)
            .minimizable(false)
            .maximizable(false)
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .hidden_title(true)
            .always_on_top(true)
            .visible_on_all_workspaces(true)
            .accept_first_mouse(true)
            .focused(false)
            .visible(false)
            .build();
        match made {
            Ok(w) => {
                hide_buttons(&w);
                std::thread::spawn(move || follow(&a, &w));
            }
            Err(e) => eprintln!("подсказка не открылась: {e}"),
        }
    });
}

/// Человек закрывает программу сам, открывать её снова не нужно.
pub fn stay_closed() {
    if let Some(mut c) = WATCH.lock().unwrap().take() {
        let _ = c.kill();
        let _ = c.wait();
    }
}

/// Кнопки закрытия, сворачивания и увеличения подсказке не нужны: у неё свой крестик.
fn hide_buttons(w: &WebviewWindow) {
    let Ok(p) = w.ns_window() else { return };
    let win = unsafe { &*(p as *const NSWindow) };
    for b in [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton] {
        if let Some(b) = win.standardWindowButton(b) {
            b.setHidden(true);
        }
    }
}

/// Держится у окна настроек, пока доступ не выдан или настройки не закрыли.
fn follow(app: &AppHandle, w: &WebviewWindow) {
    let s = app.state::<Shared>().inner().clone();
    let start = Instant::now();
    let mut at = None;
    let mut lost = Instant::now();
    let mut checked = Instant::now();
    let mut dialog = Over::Nothing;
    let mut told = false;
    let mut told_at = Instant::now();
    while app.get_webview_window("helper").is_some() {
        match settings_window() {
            Some((r, over)) => {
                lost = Instant::now();
                // Повторяем раз в секунду: подсказка могла ещё не загрузиться, а лишние сообщения она пропускает.
                if over != dialog || told_at.elapsed() > Duration::from_secs(1) {
                    told_at = Instant::now();
                    dialog = over;
                    let _ = w.emit("dialog", over);
                    #[cfg(debug_assertions)]
                    let _ = w.eval("setTimeout(()=>window.__TAURI_INTERNALS__.invoke('ui_log',{text:document.body.innerText}),300)");
                }
                let to = beside(r, area_of(w, r));
                // Двигаем, только когда сдвинулись настройки: подсказку можно отодвинуть рукой.
                if at != Some(to) {
                    let _ = w.set_position(LogicalPosition::new(to.0, to.1));
                    if at.is_none() {
                        let _ = w.show();
                    }
                    at = Some(to);
                }
            }
            // Окна настроек нет на экране: сначала даём ему открыться.
            None if lost.elapsed() > Duration::from_secs(if at.is_some() { 2 } else { 15 }) => break,
            None => {}
        }
        if checked.elapsed() > Duration::from_secs(2) {
            checked = Instant::now();
            if s.full_access.load(Acquire) || access::full(&s.home) {
                let _ = w.emit("granted", true);
                // macOS ещё может предложить закрыть программу, поэтому сторож ждёт немного дольше подсказки.
                std::thread::spawn(|| {
                    std::thread::sleep(Duration::from_secs(120));
                    stay_closed();
                });
                std::thread::sleep(Duration::from_secs(4));
                break;
            }
            // Доступ выдан, но работающая программа увидит его только после перезапуска.
            if !told && access::granted_to_new() {
                told = true;
                let _ = w.emit("granted", false);
            }
        }
        if start.elapsed() > Duration::from_secs(900) {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let _ = w.close();
}

/// Начинает системное перетаскивание самого приложения, как из Finder.
pub fn drag(app: &AppHandle, w: WebviewWindow) {
    let Some(path) = bundle() else { return };
    let _ = app.run_on_main_thread(move || {
        let icon = drag::Image::Raw(include_bytes!("../icons/64x64.png").to_vec());
        let done = drag::start_drag(&w, drag::DragItem::Files(vec![path]), icon, |_, _| {}, Default::default());
        if let Err(e) = done {
            eprintln!("перетаскивание не началось: {e}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_graphics::geometry::{CGPoint, CGSize};
    fn r(x: f64, y: f64, w: f64, h: f64) -> CGRect {
        CGRect::new(&CGPoint::new(x, y), &CGSize::new(w, h))
    }

    #[test]
    fn helper_stands_beside_settings() {
        let screen = (0.0, 39.0, 2056.0, 1245.0);
        assert_eq!(beside(r(595.0, 332.0, 865.0, 625.0), screen), (1474.0, 422.0));
        // Справа тесно: слева.
        assert_eq!(beside(r(1100.0, 100.0, 865.0, 625.0), screen).0, 1100.0 - GAP - W);
        // Настройки у самого низа: карточка всё равно целиком на экране.
        let (_, y) = beside(r(595.0, 1000.0, 865.0, 625.0), screen);
        assert!(y + H <= 1245.0);
        // Ноутбук, настройки посередине: сбоку помещается.
        assert!(beside(r(302.0, 100.0, 865.0, 625.0), (0.0, 39.0, 1470.0, 880.0)).0 >= 302.0 + 865.0);
        // Тесно с обеих сторон: у края, но на экране.
        let (x, _) = beside(r(250.0, 100.0, 865.0, 625.0), (0.0, 39.0, 1280.0, 760.0));
        assert_eq!(x, 0.0);
    }

    #[test]
    fn dialogs_are_told_apart() {
        let main = r(595.0, 332.0, 865.0, 625.0);
        let over = |w, h| sort_out(&[r(700.0, 380.0, w, h), main]).unwrap();
        // Размеры сняты с macOS 27.3.
        assert_eq!(over(880.0, 448.0).1, Over::Picker);
        assert_eq!(over(540.0, 672.0).1, Over::Review);
        assert_eq!(over(540.0, 672.0).0.size.width, 865.0);
        assert_eq!(over(304.0, 220.0).1, Over::Ask);
        assert_eq!(sort_out(&[main]).unwrap().1, Over::Nothing);
        assert!(sort_out(&[]).is_none());
    }
}
