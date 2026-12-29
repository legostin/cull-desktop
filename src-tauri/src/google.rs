//! Подключение Google Диска: ключ приложения и вход хранятся в Связке ключей.
use safer_core::cloud::Place;
use safer_core::gdrive::{self, Drive, Key, Urls};
use safer_core::msg::Msg;
use security_framework::passwords as chain;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::Duration;

/// Google Диск пока выключен: его нет ни в списке облаков, ни в настройках. Чтобы вернуть, поставьте true
/// и упомяните его снова в «cloud.none» (locales) и README. Уже выгруженное из журнала возвращается и так.
pub const ON: bool = false;
pub const ID: &str = "google-api";
const SERVICE: &str = if cfg!(debug_assertions) { "Space Safer Test: Google Drive" } else { "Space Safer: Google Drive" };

#[derive(Serialize, Deserialize, Clone, Default)]
struct Saved {
    key: Option<Key>,
    refresh: Option<String>,
    account: String,
}

/// Связку читаем один раз за запуск и только когда человек дошёл до облаков.
static SAVED: Mutex<Option<Saved>> = Mutex::new(None);
static STOP: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);

fn saved() -> Saved {
    SAVED
        .lock()
        .unwrap()
        .get_or_insert_with(|| {
            if fake().is_some() {
                return Saved::default();
            }
            let b = chain::get_generic_password(SERVICE, "google").unwrap_or_default();
            serde_json::from_slice(&b).unwrap_or_default()
        })
        .clone()
}
fn save(s: Saved) -> Result<(), Msg> {
    if fake().is_none() {
        chain::set_generic_password(SERVICE, "google", &serde_json::to_vec(&s).map_err(Msg::os)?).map_err(Msg::os)?;
    }
    *SAVED.lock().unwrap() = Some(s);
    Ok(())
}

/// Сервер проверки. Тестовая копия живёт в чужой домашней папке, где Связки ключей нет, и хранит всё в памяти.
fn fake() -> Option<String> {
    std::env::var("SPACE_SAFER_GOOGLE").ok().filter(|_| cfg!(debug_assertions))
}

/// Адреса Google, в отладочной сборке их можно направить на сервер проверки.
fn urls() -> Urls {
    match fake() {
        Some(b) => Urls {
            auth: format!("{b}/auth"),
            token: format!("{b}/token"),
            revoke: format!("{b}/revoke"),
            api: format!("{b}/api"),
            upload: format!("{b}/upload"),
        },
        None => Urls::default(),
    }
}

#[derive(Serialize)]
pub struct Link {
    key: bool,
    account: Option<String>,
}
pub fn link() -> Link {
    let s = saved();
    Link { key: s.key.is_some(), account: s.refresh.map(|_| s.account) }
}

/// Берёт ключ из файла, скачанного в Google Cloud.
pub fn set_key(path: &str) -> Result<(), Msg> {
    if std::fs::metadata(path).map_err(Msg::os)?.len() > 100_000 {
        return Err("google.bad_key".into());
    }
    let key = Key::parse(&std::fs::read_to_string(path).map_err(|_| "google.bad_key")?)?;
    save(Saved { key: Some(key), ..Default::default() })
}

pub fn connect(page: &str) -> Result<(), Msg> {
    let s = saved();
    let key = s.key.ok_or("google.bad_key")?;
    if BUSY.swap(true, AcqRel) {
        return Err("cloud.busy".into());
    }
    STOP.store(false, Release);
    let stop = || STOP.load(Acquire);
    let out = (|| {
        let open = |url: &str| {
            // На сервере проверки вместо браузера человека хватает curl.
            let (tool, flag) = if fake().is_none() { ("/usr/bin/open", "-u") } else { ("/usr/bin/curl", "-sLo/dev/null") };
            // Ждать здесь нельзя: ответ браузера примем только после возврата.
            if let Ok(mut c) = std::process::Command::new(tool).args([flag, url]).spawn() {
                std::thread::spawn(move || c.wait());
            }
        };
        let refresh = gdrive::sign_in(&urls(), &key, page, open, stop)?;
        let mut d = Drive::new(urls(), key.clone(), refresh.clone(), &stop);
        d.patience = Duration::from_secs(20);
        let account = d.about()?.account;
        save(Saved { key: Some(key.clone()), refresh: Some(refresh), account })
    })();
    BUSY.store(false, Release);
    out
}
pub fn cancel() {
    STOP.store(true, Release);
}

/// Отключает и отзывает доступ у Google. Ключ приложения остаётся, чтобы войти снова.
pub fn forget() -> Result<(), Msg> {
    let s = saved();
    if let Some(r) = &s.refresh {
        gdrive::sign_out(&urls(), r);
    }
    save(Saved { key: s.key, ..Default::default() })
}

pub fn drive<'a>(cancelled: &'a dyn Fn() -> bool) -> Option<Drive<'a>> {
    let s = saved();
    Some(Drive::new(urls(), s.key?, s.refresh?, cancelled))
}

/// Место для окна выгрузки. Без связи или с истёкшим входом видно, в чём дело.
pub fn place(say: impl Fn(&Msg) -> String) -> Option<Place> {
    let mut d = drive(&|| false)?;
    d.patience = Duration::ZERO;
    let (account, free, trouble) = match d.about() {
        Ok(a) => (a.account, a.free, None),
        Err(e) => (saved().account, None, Some(say(&e))),
    };
    Some(Place { id: ID.into(), name: "Google Drive", account: Some(account), root: String::new(), free, trouble })
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Пишет в настоящую Связку ключей под именем проверки и убирает за собой.
    #[test]
    #[ignore]
    fn keychain_keeps_the_sign_in() {
        let key = Key { id: "x".into(), secret: "s".into() };
        save(Saved { key: Some(key.clone()), refresh: Some("r".into()), account: "a@example.com".into() }).unwrap();
        *SAVED.lock().unwrap() = None;
        let s = saved();
        assert_eq!((s.key, s.refresh.as_deref(), s.account.as_str()), (Some(key), Some("r"), "a@example.com"));
        chain::delete_generic_password(SERVICE, "google").unwrap();
    }
}
