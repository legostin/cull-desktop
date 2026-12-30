//! Новые версии: проверка при запуске и раз в сутки, установка только по кнопке.
//! Файл обновления подписан ключом разработчика приложения, без верной подписи он не установится.
use crate::state::App;
use crate::{i18n, notify, offload};
use safer_core::msg::Msg;
use safer_core::now;
use serde::Serialize;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::*};
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::{Update, UpdaterExt};

static FOUND: Mutex<Option<Update>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);

#[derive(Serialize)]
pub struct Version {
    now: String,
    new: Option<String>,
    notes: Option<String>,
}
pub fn version(app: &AppHandle) -> Version {
    let f = FOUND.lock().unwrap();
    Version {
        now: app.package_info().version.to_string(),
        new: f.as_ref().map(|u| u.version.clone()),
        notes: f.as_ref().and_then(|u| u.body.clone()).filter(|b| !b.is_empty()),
    }
}

pub async fn check(app: &AppHandle) -> Result<(), Msg> {
    let mut b = app.updater_builder().timeout(std::time::Duration::from_secs(30));
    if let Some(u) = std::env::var("SPACE_SAFER_UPDATE").ok().filter(|_| cfg!(debug_assertions)) {
        b = b.endpoints(vec![u.parse().map_err(Msg::os)?]).map_err(Msg::os)?;
    }
    let found = b.build().map_err(Msg::os)?.check().await.map_err(|_| "update.offline")?;
    *FOUND.lock().unwrap() = found;
    Ok(())
}

/// Проверка без участия человека: при каждом запуске и раз в сутки. О каждой версии сообщает один раз.
pub fn look(app: &AppHandle, s: &App, launch: bool) {
    let last: i64 = s.setting("update_last", "0").parse().unwrap_or(0);
    if s.setting("update", "1") != "1" || (!launch && now() - last < 86_400) {
        return;
    }
    // Сразу после входа в систему сети может ещё не быть. Неудачу не запоминаем: через час попробуем снова.
    let mut ok = tauri::async_runtime::block_on(check(app)).is_ok();
    if !ok && launch {
        std::thread::sleep(std::time::Duration::from_secs(60));
        ok = tauri::async_runtime::block_on(check(app)).is_ok();
    }
    if !ok {
        return;
    }
    let _ = s.history.lock().unwrap().set("update_last", &now().to_string());
    let v = version(app);
    let Some(new) = v.new else { return };
    let _ = app.emit("changed", ());
    if new != s.setting("update_told", "") {
        let _ = s.history.lock().unwrap().set("update_told", &new);
        notify::show("update", &i18n::t("update.found", &[("version", &new)]), &i18n::t("update.found_body", &[]));
    }
}

/// Скачивает, проверяет подпись, заменяет приложение и запускает новую версию.
pub async fn install(app: &AppHandle, s: &App) -> Result<(), Msg> {
    let u = FOUND.lock().unwrap().clone().ok_or(Msg::new("update.none"))?;
    // Замена посреди удаления или выгрузки оборвала бы их.
    if s.cleaning.load(Acquire) || offload::busy() || BUSY.swap(true, AcqRel) {
        return Err("err.busy".into());
    }
    let mut got = 0u64;
    let out = u
        .download_and_install(
            |n, total| {
                got += n as u64;
                let _ = app.emit("update", (got, total));
            },
            || {},
        )
        .await;
    BUSY.store(false, Release);
    out.map_err(|e| Msg::new("update.failed").with("text", e))?;
    let _ = s.engine.save();
    app.restart()
}
