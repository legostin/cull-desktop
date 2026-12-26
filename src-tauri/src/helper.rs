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

const W: f64 = 460.0;
const H: f64 = 204.0;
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

/// Самое большое обычное окно Системных настроек, в точках от левого верхнего угла экрана,
/// и открыто ли рядом с ним ещё одно: это окно выбора файла после «+».
fn settings_window() -> Option<(CGRect, bool)> {
    let apps = NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(
        "com.apple.systempreferences",
    ));
    let pid = apps.iter().next()?.processIdentifier() as i64;
    let list =
        copy_window_info(kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID)?;
    let mut best: Option<CGRect> = None;
    let mut wide = 0;
    for w in list.iter() {
        let d: CFDictionary<CFString, CFType> = unsafe { CFDictionary::wrap_under_get_rule(*w as _) };
        let get = |k| d.find(unsafe { CFString::wrap_under_get_rule(k) });
        let int = |k| get(k).and_then(|v| v.downcast::<CFNumber>()).and_then(|n| n.to_i64());
        // Слой 8: окно выбора программы, когда настройки впереди.
        if int(unsafe { kCGWindowOwnerPID }) != Some(pid) || !int(unsafe { kCGWindowLayer }).is_some_and(|l| (0..=8).contains(&l)) {
            continue;
        }
        let Some(r) = get(unsafe { kCGWindowBounds })
            .and_then(|b| b.downcast::<CFDictionary>())
            .and_then(|b| CGRect::from_dict_representation(&b))
        else {
            continue;
        };
        wide += (r.size.width > 400.0 && r.size.height > 250.0) as u32;
        if r.size.width > 300.0 && best.is_none_or(|b| r.size.height > b.size.height) {
            best = Some(r);
        }
    }
    best.map(|b| (b, wide > 1))
}

/// Под окном настроек, а если снизу нет места, то поверх его нижнего края.
fn beside(r: CGRect, bottom: f64) -> (f64, f64) {
    let x = r.origin.x + (r.size.width - W) / 2.0;
    let under = r.origin.y + r.size.height + 10.0;
    let y = if under + H <= bottom { under } else { (r.origin.y + r.size.height).min(bottom) - H - 14.0 };
    (x, y)
}

fn bottom_of(w: &WebviewWindow, r: CGRect) -> f64 {
    let mid = r.origin.x + r.size.width / 2.0;
    let monitors = w.available_monitors().unwrap_or_default();
    let frame = |m: &tauri::Monitor| {
        let k = m.scale_factor();
        let (p, s) = (m.position().to_logical::<f64>(k), m.size().to_logical::<f64>(k));
        (p.x, p.y, s.width, s.height)
    };
    monitors
        .iter()
        .map(frame)
        .find(|f| mid >= f.0 && mid < f.0 + f.2 && r.origin.y >= f.1 && r.origin.y < f.1 + f.3)
        .map_or(f64::MAX, |f| f.1 + f.3)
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
            .title("Space Safer")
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
    let mut dialog = false;
    let mut told = false;
    let mut told_at = Instant::now();
    while app.get_webview_window("helper").is_some() {
        match settings_window() {
            Some((r, more)) => {
                lost = Instant::now();
                // Повторяем раз в секунду: подсказка могла ещё не загрузиться, а лишние сообщения она пропускает.
                if more != dialog || told_at.elapsed() > Duration::from_secs(1) {
                    told_at = Instant::now();
                    dialog = more;
                    let _ = w.emit("dialog", more);
                    #[cfg(debug_assertions)]
                    let _ = w.eval("setTimeout(()=>window.__TAURI_INTERNALS__.invoke('ui_log',{text:document.body.innerText}),300)");
                }
                let to = beside(r, bottom_of(w, r));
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
    #[test]
    fn helper_stays_on_screen() {
        let r = |y, h| CGRect::new(&CGPoint::new(100.0, y), &CGSize::new(720.0, h));
        assert_eq!(beside(r(50.0, 600.0), 1000.0), (230.0, 660.0));
        let (_, y) = beside(r(200.0, 750.0), 1000.0);
        assert!(y + H <= 1000.0 && y > 200.0);
        let (_, y) = beside(r(500.0, 750.0), 1000.0);
        assert!(y + H <= 1000.0);
    }
}
