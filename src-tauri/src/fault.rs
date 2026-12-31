//! Журнал ошибок рядом с настройками: по нему видно, что случилось внутри программы. Никуда не отправляется.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static FILE: OnceLock<PathBuf> = OnceLock::new();
/// Больше журнал не растёт: старая половина уходит в errors.old.log.
const MOST: u64 = 256 << 10;

/// Включает запись. Причина внутренней ошибки попадёт сюда раньше, чем поток остановится.
pub fn setup(data: &Path) {
    let _ = FILE.set(data.join("errors.log"));
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let text = p.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.payload().downcast_ref::<String>().cloned());
        let at = p.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        note(&format!("внутренняя ошибка, поток {}, {at}: {}", std::thread::current().name().unwrap_or("без имени"), text.unwrap_or_default()));
        usual(p);
    }));
}

pub fn note(text: &str) {
    eprintln!("{text}");
    let Some(f) = FILE.get() else { return };
    if f.metadata().is_ok_and(|m| m.len() > MOST) {
        let _ = std::fs::rename(f, f.with_extension("old.log"));
    }
    let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let line = format!("{when} {} {}\n", env!("CULL_VERSION"), text.replace('\n', " "));
    let _ = std::fs::OpenOptions::new().create(true).append(true).open(f).and_then(|mut f| f.write_all(line.as_bytes()));
}

#[cfg(test)]
mod tests {
    /// Поток упал, программа жива, причина записана, а общие данные не заперты.
    #[test]
    fn panic_is_written_down_and_survived() {
        let d = std::env::temp_dir().join(format!("cull-fault-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        super::setup(&d);
        let m = parking_lot::Mutex::new(1);
        let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _g = m.lock();
            panic!("проверка\nв две строки");
        }));
        assert!(out.is_err() && *m.lock() == 1);
        let text = std::fs::read_to_string(d.join("errors.log")).unwrap();
        assert!(text.contains("fault.rs") && text.contains("проверка в две строки") && text.contains(env!("CULL_VERSION")), "{text}");
        std::fs::remove_dir_all(d).unwrap();
    }
}
