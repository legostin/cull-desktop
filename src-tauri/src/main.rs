#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod access;
mod commands;
mod fault;
mod google;
mod helper;
mod i18n;
mod look;
mod notify;
mod offload;
mod programs;
mod state;
mod thumb;
mod tidy;
mod tray;
mod update;

// Системный распределитель держит у себя сотни мегабайт после обхода диска, этот отдаёт их обратно.
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

use state::{App, Shared};
use std::sync::Arc;
use tauri_plugin_autostart::ManagerExt;
use tauri::window::{Effect, EffectState, EffectsBuilder};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};

/// Окно создаётся по требованию и уничтожается при закрытии: в фоне остаётся только значок.
pub fn open_window(app: &AppHandle, page: &str) {
    let (a, page) = (app.clone(), page.to_string());
    let _ = app.run_on_main_thread(move || {
        let _ = a.set_activation_policy(tauri::ActivationPolicy::Regular);
        if let Some(w) = a.get_webview_window("main") {
            let _ = w.show();
            let _ = w.set_focus();
            let _ = w.emit("page", page);
            return;
        }
        let made = WebviewWindowBuilder::new(&a, "main", WebviewUrl::App(format!("index.html#{page}").into()))
            .title(safer_core::NAME)
            .inner_size(1120.0, 740.0)
            .min_inner_size(820.0, 560.0)
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .hidden_title(true)
            // Под боковой панелью просвечивает рабочий стол, как в программах самой macOS.
            .transparent(true)
            .effects(EffectsBuilder::new().effect(Effect::Sidebar).state(EffectState::FollowsWindowActiveState).build())
            .build();
        match made {
            Ok(w) => {
                let _ = w.set_focus();
            }
            Err(e) => fault::note(&format!("окно не открылось: {e}")),
        }
    });
}

/// Только в отладочной сборке: выполняет сценарий проверки в настоящем окне.
#[cfg(debug_assertions)]
fn drive(app: &AppHandle) {
    let Some(js) = std::env::var("SPACE_SAFER_SCRIPT").ok().and_then(|p| std::fs::read_to_string(p).ok()) else {
        return;
    };
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(3));
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.eval(js);
        }
    });
}

fn main() {
    if access::service() {
        return;
    }
    safer_core::sys::never_download_cloud_files();
    access::close_former();
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| open_window(app, "home")))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--hidden"]),
        ))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            commands::status,
            commands::treemap,
            commands::inside,
            commands::junk,
            commands::denied,
            commands::slice,
            commands::trash_list,
            commands::trash_empty,
            commands::volumes,
            commands::big_files,
            commands::direct,
            commands::set_age,
            commands::search,
            commands::search_small,
            commands::search_stop,
            commands::look,
            commands::thumb,
            commands::clean,
            commands::trash_path,
            commands::reveal,
            commands::icon,
            commands::agents,
            commands::apps,
            commands::app_pieces,
            commands::uninstall,
            commands::cloud_places,
            commands::cloud_send,
            commands::cloud_check,
            commands::cloud_back,
            commands::cloud_stop,
            commands::cloud_jobs,
            commands::cloud_dismiss,
            commands::google_link,
            commands::google_key,
            commands::google_connect,
            commands::google_cancel,
            commands::google_forget,
            commands::changes,
            commands::set_auto,
            commands::auto_preview,
            commands::journal,
            commands::restore,
            commands::dupes,
            commands::dupes_find,
            commands::dupes_stop,
            commands::dupes_trash,
            commands::repos,
            commands::history,
            commands::folders,
            commands::add_folder,
            commands::remove_folder,
            commands::growth,
            commands::alerts,
            commands::settings,
            commands::set_setting,
            commands::rescan,
            commands::open_access_settings,
            commands::drag_app,
            commands::close_helper,
            commands::access,
            commands::allow_folder,
            commands::folders_settings,
            commands::install_app,
            commands::restart_app,
            commands::set_rule,
            commands::set_folder_rule,
            commands::set_quiet,
            commands::set_shield,
            commands::copies,
            commands::version,
            commands::update_check,
            commands::update_install,
            commands::ui_log,
        ])
        .setup(|app| {
            let data: std::path::PathBuf = match std::env::var("SPACE_SAFER_DATA") {
                Ok(d) => d.into(),
                Err(_) => app.path().app_data_dir()?,
            };
            std::fs::create_dir_all(&data)?;
            fault::setup(&data);
            let s: Shared = Arc::new(App::new(data)?);
            i18n::choose(&s.setting("lang", "auto"));
            commands::theme(app.handle(), &s.setting("theme", "auto"));
            app.manage(s.clone());
            let h = app.handle().clone();
            tray::create(&h)?;
            let click = h.clone();
            notify::setup(move |id| open_window(&click, if id == "low" { "clean/low" } else { "home" }));
            if s.setting("notify", "1") == "1" {
                notify::ask_permission();
            }
            if std::env::args().any(|a| a == "--hidden") {
                h.set_activation_policy(tauri::ActivationPolicy::Accessory)?;
            } else {
                let args: Vec<String> = std::env::args().collect();
                let page = args.iter().position(|a| a == "--page").and_then(|i| args.get(i + 1));
                open_window(&h, page.map_or("home", |p| p));
            }
            // Автозапуск помнит прежнее место программы: после переноса записываем новое.
            if s.setting("moved", "0") == "1" {
                let _ = s.history.lock().set("moved", "0");
                let a = h.autolaunch();
                if a.is_enabled().unwrap_or(false) {
                    let _ = a.enable();
                }
            }
            if access::retire_former(&s.home, &app.config().identifier) {
                let _ = h.autolaunch().enable();
            }
            #[cfg(debug_assertions)]
            drive(&h);
            offload::resume(&h, &s);
            std::thread::spawn(move || state::run(h, s));
            Ok(())
        })
        .on_window_event(|w, e| {
            if matches!(e, WindowEvent::Destroyed) && w.label() == "main" {
                let _ = w.app_handle().set_activation_policy(tauri::ActivationPolicy::Accessory);
            }
        })
        .build(tauri::generate_context!())
        .expect("запуск программы")
        .run(|app, e| match e {
            RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
            RunEvent::Exit => app.state::<Shared>().leave(),
            RunEvent::Reopen { .. } => open_window(app, "home"),
            _ => {}
        });
}
