//! Автоочистка по правилу человека и журнал всего удалённого.
use crate::state::App;
use crate::{i18n, notify};
use safer_core::auto::{self, Auto};
use safer_core::clean::{self, Outcome};
use safer_core::junk::Item;
use safer_core::msg::Msg;
use safer_core::now;
use std::sync::atomic::Ordering::*;
use tauri::{AppHandle, Emitter};

pub fn rule(s: &App) -> Auto {
    s.json::<Auto>("auto").tidy()
}

/// Что ушло бы прямо сейчас.
pub fn preview(s: &App, rule: &Auto) -> Vec<Item> {
    auto::choose(&s.find_junk(60), &rule.clone().tidy(), s.disk().free, now())
}

/// Записывает удалённое сразу: если программу закроют посреди очистки, вернуть можно будет и то, что уже ушло.
pub fn log(s: &App, how: &str, o: &Outcome) {
    if o.error.is_none()
        && let Err(e) = s.history.lock().add_removed(now(), how, std::slice::from_ref(o))
    {
        crate::fault::note(&format!("журнал очисток: {e}"));
    }
}

/// Не чаще раза в сутки, только в Корзину и всегда с отчётом.
pub fn run(app: &AppHandle, s: &App) {
    let rule = rule(s);
    let last: i64 = s.setting("auto_last", "0").parse().unwrap_or(0);
    if !rule.on || now() - last < 86_400 {
        return;
    }
    let items = preview(s, &rule);
    let (false, Ok(guard)) = (items.is_empty(), s.guard()) else { return };
    let Ok(hand) = s.hand(true, false) else { return };
    let _ = s.history.lock().set("auto_last", &now().to_string());
    let out = clean::clean(&items, &guard, false, &Default::default(), |_, o| {
        log(s, "auto", o);
        !s.leaving.load(Acquire)
    });
    let gone: Vec<&Outcome> = out.iter().filter(|o| o.error.is_none()).collect();
    s.engine.removed(&gone.iter().map(|o| o.path.clone()).collect::<Vec<_>>());
    drop(hand);
    s.find_junk(0);
    let _ = app.emit("changed", ());
    if !gone.is_empty() {
        let size = i18n::size(gone.iter().map(|o| o.size).sum());
        let body = i18n::t("notify.auto_body", &[("size", &size), ("n", &gone.len().to_string())]);
        notify::show("auto", &i18n::t("notify.auto_title", &[]), &body);
    }
}

pub fn restore(s: &App, id: i64) -> Result<(), Msg> {
    let list = s.history.lock().removed(i64::MAX).map_err(Msg::os)?;
    let r = list.into_iter().find(|r| r.id == id && r.restored.is_none()).ok_or(Msg::new("journal.gone"))?;
    let back = r.back.ok_or(Msg::new("journal.gone"))?;
    clean::restore(&r.path, &back, r.ino)?;
    s.history.lock().set_restored(id, now()).map_err(Msg::os)
}
