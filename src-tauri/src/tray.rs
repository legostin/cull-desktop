//! Значок в строке меню.
use crate::state::Shared;
use crate::{i18n, open_window};
use std::sync::Mutex;
use std::sync::atomic::Ordering::*;
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Wry, image::Image};
use tauri_plugin_autostart::ManagerExt;

static SHOWN: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    TrayIconBuilder::with_id("tray")
        .icon_templated(Image::from_bytes(include_bytes!("../icons/tray.png"))?)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, e| match e.id().as_ref() {
            "quit" => {
                crate::helper::stay_closed();
                let _ = app.state::<Shared>().engine.save_if_older(3600);
                app.exit(0);
            }
            "login" => {
                let a = app.autolaunch();
                let _ = if a.is_enabled().unwrap_or(false) { a.disable() } else { a.enable() };
                SHOWN.lock().unwrap().clear();
                update(app, app.state::<Shared>().inner());
            }
            "clean" => open_window(app, "clean"),
            "folders" => open_window(app, "folders"),
            _ => open_window(app, "home"),
        })
        .build(app)?;
    Ok(())
}

/// Меню пересобирается, только если текст изменился: открытое меню не мигает.
pub fn update(app: &AppHandle, s: &Shared) {
    let d = s.disk();
    let title = (s.setting("tray_title", "1") == "1" && d.total > 0).then(|| i18n::size(d.free));
    let pct = if d.total > 0 { (d.used * 100 / d.total).to_string() } else { "0".into() };
    let mut lines = vec![
        i18n::t("tray.free", &[("free", &i18n::size(d.free)), ("total", &i18n::size(d.total))]),
        i18n::t("tray.used", &[("used", &i18n::size(d.used)), ("pct", &pct)]),
        i18n::t("tray.junk", &[("size", &i18n::size(s.reclaim.load(Acquire)))]),
    ];
    let folders = s.history.lock().unwrap().folders().unwrap_or_default();
    let mut f: Vec<(String, u64)> =
        folders.into_iter().filter_map(|p| s.folder_size(&p).map(|z| (p, z))).collect();
    f.sort_by_key(|x| std::cmp::Reverse(x.1));
    for (p, z) in f.iter().take(5) {
        lines.push(format!("{}: {}", p.rsplit('/').next().unwrap_or(p), i18n::size(*z)));
    }
    let login = app.autolaunch().is_enabled().unwrap_or(false);
    let mut key = lines.clone();
    key.extend([title.clone().unwrap_or_default(), login.to_string(), i18n::current().into()]);
    if *SHOWN.lock().unwrap() == key {
        return;
    }
    *SHOWN.lock().unwrap() = key;
    let a = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(tray) = a.tray_by_id("tray") else { return };
        let build = || -> tauri::Result<Menu<Wry>> {
            let item = |id: &str, text: &str| MenuItem::with_id(&a, id, text, true, None::<&str>);
            let mut v: Vec<Box<dyn IsMenuItem<Wry>>> = vec![
                Box::new(item("home", &lines[0])?),
                Box::new(item("home2", &lines[1])?),
                Box::new(item("clean", &lines[2])?),
                Box::new(PredefinedMenuItem::separator(&a)?),
            ];
            for (i, l) in lines[3..].iter().enumerate() {
                v.push(Box::new(MenuItem::with_id(&a, format!("folders{i}"), l, true, None::<&str>)?));
            }
            if lines.len() > 3 {
                v.push(Box::new(PredefinedMenuItem::separator(&a)?));
            }
            v.push(Box::new(item("open", &i18n::t("tray.open", &[]))?));
            v.push(Box::new(CheckMenuItem::with_id(&a, "login", i18n::t("set.login", &[]), true, login, None::<&str>)?));
            v.push(Box::new(item("quit", &i18n::t("tray.quit", &[]))?));
            let refs: Vec<&dyn IsMenuItem<Wry>> = v.iter().map(|b| b.as_ref()).collect();
            Menu::with_items(&a, &refs)
        };
        if let Ok(m) = build() {
            let _ = tray.set_menu(Some(m));
        }
        let _ = tray.set_title(Some(title.unwrap_or_default()));
    });
}
