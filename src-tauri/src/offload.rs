//! Выгрузка в облако: одна за раз, с прогрессом и отменой.
use crate::state::App;
use crate::{google, i18n, tidy};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2_foundation::{NSProgress, NSString, NSURL};
use safer_core::clean::{self, Outcome};
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::AppHandle;
use safer_core::cloud::{self, Moved, Place, Progress, Sent};
use safer_core::msg::Msg;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::Duration;

static BUSY: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);

/// Доля отправленного внутри одного файла: её публикует система, ту же показывает Finder.
#[derive(Default)]
struct Live {
    asked: RefCell<HashSet<PathBuf>>,
    seen: Arc<Mutex<Vec<(PathBuf, Retained<NSProgress>)>>>,
}
impl Live {
    fn part(&self, app: &AppHandle, p: &Path) -> f64 {
        // Мелкие файлы уходят целиком быстрее, чем успеет сдвинуться полоса.
        const BIG: u64 = 20_000_000;
        let mut asked = self.asked.borrow_mut();
        if asked.len() < 50 && !asked.contains(p) && p.metadata().is_ok_and(|m| m.len() > BIG) {
            asked.insert(p.to_path_buf());
            let (seen, path) = (self.seen.clone(), p.to_path_buf());
            // Подписка живёт до выхода из приложения, событий без отправки у неё нет.
            let _ = app.run_on_main_thread(move || unsafe {
                let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
                let on = RcBlock::new(move |g: std::ptr::NonNull<NSProgress>| {
                    if let Some(g) = Retained::retain(g.as_ptr()) {
                        seen.lock().unwrap().push((path.clone(), g));
                    }
                    std::ptr::null_mut()
                });
                NSProgress::addSubscriberForFileURL_withPublishingHandler(&url, RcBlock::as_ptr(&on));
            });
        }
        let seen = self.seen.lock().unwrap();
        seen.iter().rev().find(|x| x.0 == p).map_or(0.0, |x| x.1.fractionCompleted().clamp(0.0, 1.0))
    }
}

/// Папка вместо облака для проверки. Работает только в отладочной сборке.
fn pretend() -> Option<String> {
    std::env::var("SPACE_SAFER_CLOUD").ok().filter(|_| cfg!(debug_assertions))
}

pub fn places(s: &App) -> Vec<Place> {
    match pretend() {
        Some(root) => vec![Place { id: "test".into(), name: "Test", account: None, root, free: Some(1_000_000_000), trouble: None }],
        None => {
            let mut v = cloud::places(&s.home);
            let say = |e: &Msg| {
                let args: Vec<(&str, &str)> = e.args.iter().map(|(k, v)| (*k, v.as_str())).collect();
                i18n::t(e.code, &args)
            };
            if let Some(g) = google::place(say) {
                // Тот же диск через папку программы Google второй раз не показываем.
                v.retain(|p| p.name != g.name || p.account != g.account);
                v.push(g);
            }
            v
        }
    }
}

pub fn busy() -> bool {
    BUSY.load(Acquire)
}

pub fn stop() {
    STOP.store(true, Release);
}

pub fn run(app: &AppHandle, s: &App, path: &str, place: &str, step: impl FnMut(&Progress)) -> Result<Moved, Msg> {
    if BUSY.swap(true, AcqRel) {
        return Err("cloud.busy".into());
    }
    STOP.store(false, Release);
    let out = go(app, s, path, place, step);
    BUSY.store(false, Release);
    out
}

fn go(app: &AppHandle, s: &App, path: &str, place: &str, mut step: impl FnMut(&Progress)) -> Result<Moved, Msg> {
    let place = places(s).into_iter().find(|p| p.id == place).ok_or(Msg::new("cloud.none"))?;
    let (ino, size) = {
        let t = s.engine.tree.read().unwrap();
        let n = &t.nodes[cloud::check_source(&t, path, &s.home)? as usize];
        (n.ino, n.size)
    };
    clean::same_object(path, ino)?;
    if let Some(t) = place.trouble {
        return Err(Msg::os(t));
    }
    if place.free.is_some_and(|f| f < size) {
        return Err("cloud.no_room".into());
    }
    let finish = |mut m: Moved| {
        // Облако подтвердило каждый файл. Только теперь трогаем оригинал, и только через Корзину.
        clean::same_object(path, ino)?;
        let back = clean::trash(path)?;
        tidy::log(s, "cloud", &[Outcome { path: path.into(), size, error: None, back }]);
        s.engine.removed(&[path.to_string()]);
        m.released = m.released || cloud::release_all(&m.to);
        Ok(m)
    };
    if place.id == google::ID {
        let stop = || STOP.load(Acquire);
        let d = google::drive(&stop).ok_or(Msg::new("google.again"))?;
        return finish(d.send(path, step)?);
    }
    let began = std::time::Instant::now();
    let live = Live::default();
    let fake = pretend().is_some();
    let ask = |p: &Path| match fake {
        true if began.elapsed().as_secs() < 4 => Sent::Waiting(began.elapsed().as_secs_f64() / 4.0),
        true => Sent::Done,
        false => match cloud::ask(p) {
            Sent::Waiting(x) => Sent::Waiting(x.max(live.part(app, p))),
            other => other,
        },
    };
    let root = place.root.clone();
    let step = |p: &Progress| {
        let mut p = p.clone();
        if p.stage == "send" && p.sent < p.total && !fake {
            p.note = cloud::trouble(&root);
        }
        step(&p);
    };
    let m = cloud::send(path, &place.root, ask, || std::thread::sleep(Duration::from_secs(1)), || STOP.load(Acquire), step)?;
    finish(m)
}
