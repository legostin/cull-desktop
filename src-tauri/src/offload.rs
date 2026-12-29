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
use safer_core::cloud::{self, Moved, Place, Plan, Progress, Sent};
use safer_core::guard::{Guard, How};
use safer_core::msg::Msg;
use safer_core::pack::{self, Away};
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

fn alone<T>(f: impl FnOnce() -> Result<T, Msg>) -> Result<T, Msg> {
    if BUSY.swap(true, AcqRel) {
        return Err("cloud.busy".into());
    }
    STOP.store(false, Release);
    let out = f();
    BUSY.store(false, Release);
    out
}

/// `folder`: человек выбрал обычную папку вместо архива. `sure`: предупреждения, которые он уже прочитал.
pub fn run(app: &AppHandle, s: &App, path: &str, place: &str, folder: bool, sure: &[String], step: impl FnMut(&Progress)) -> Result<Moved, Msg> {
    alone(|| go(app, s, path, place, folder, sure, step))
}

/// Место для архива, пока он не уехал. Внутри бывают ключи из .env, поэтому папка закрыта от других людей.
struct Room(PathBuf);
impl Room {
    fn new(s: &App) -> Room {
        let r = Room(Path::new(&s.home).join("Library/Caches/app.spacesafer.desktop/pack"));
        // Остаток прошлого раза, если программу закрыли посреди работы.
        let _ = std::fs::remove_dir_all(&r.0);
        r
    }
}
impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn source(s: &App, path: &str) -> Result<(u64, u64, Plan), Msg> {
    // Фото и базы увозить можно: их копия будет в облаке. Ключам и папкам человека там не место.
    let shield = safer_core::guard::Shield { photos: false, bases: false, ..s.shield() };
    let name = path.rsplit('/').next().unwrap_or(path);
    if let Some(m) = shield.place(path, &s.home).or_else(|| shield.name(name).map(|c| Msg::new(c).with("name", name))) {
        return Err(m);
    }
    let (ino, size, mut plan) = {
        let t = s.engine.tree.read().unwrap();
        let plan = cloud::check_source(&t, path, &s.home)?;
        let n = &t.nodes[plan.id as usize];
        (n.ino, n.size, plan)
    };
    plan.count(path)?;
    if plan.pack {
        in_use(path)?;
        plan.notes.extend(pack::ties(Path::new(path), &pack::look(Path::new(path))?)?);
    }
    if plan.live {
        // Данные программы увозим, только когда ими никто не занят и внутри нет ключей.
        let how = How { names: true, recent: true, ..How::default() };
        Guard::new(&s.home, shield).check(path, how, &[]).map_err(|r| r.main)?;
    }
    Ok((ino, size, plan))
}

/// В папке прямо сейчас работает агент, терминал или сервер: увозить её из-под него нельзя.
fn in_use(path: &str) -> Result<(), Msg> {
    let below = format!("{path}/");
    match safer_core::sys::working_dirs().into_iter().find(|d| d.0 == path || d.0.starts_with(&below)) {
        Some((_, name)) => Err(Msg::new("cloud.in_use").with("name", name)),
        None => Ok(()),
    }
}

/// Как поедет папка. Причину отказа и предупреждения человек видит до выбора облака.
pub fn check(s: &App, path: &str) -> Result<Plan, Msg> {
    Ok(source(s, path)?.2)
}

fn go(app: &AppHandle, s: &App, path: &str, place: &str, folder: bool, sure: &[String], mut step: impl FnMut(&Progress)) -> Result<Moved, Msg> {
    let place = places(s).into_iter().find(|p| p.id == place).ok_or(Msg::new("cloud.none"))?;
    let (ino, size, plan) = source(s, path)?;
    // Появилось то, о чём человек ещё не знал: пусть посмотрит снова.
    if let Some(n) = plan.notes.iter().find(|n| !sure.iter().any(|s| s == *n)) {
        return Err(Msg::new(n));
    }
    let packed = plan.pack && !(folder && plan.folder);
    clean::same_object(path, ino)?;
    if let Some(t) = place.trouble {
        return Err(Msg::os(t));
    }
    if !packed && place.free.is_some_and(|f| f < size) {
        return Err("cloud.no_room".into());
    }
    let src = Path::new(path);
    let room;
    let mut what = path.to_string();
    let mut parcel = None;
    if packed {
        let before = pack::look(src)?;
        room = Room::new(s);
        let mut said = std::time::Instant::now();
        let p = pack::pack(src, &before, &room.0, &|| STOP.load(Acquire), |stage, sent, total| {
            if said.elapsed() > Duration::from_millis(100) {
                said = std::time::Instant::now();
                step(&Progress { stage, sent, total, files: 1, ..Default::default() });
            }
        })?;
        if place.free.is_some_and(|f| f < p.len) {
            return Err("cloud.no_room".into());
        }
        what = p.file.to_string_lossy().into_owned();
        parcel = Some((before, p));
    }
    let mut m = if place.id == google::ID {
        let stop = || STOP.load(Acquire);
        google::drive(&stop).ok_or(Msg::new("google.again"))?.send(&what, step)?
    } else {
        through_folder(app, &what, &place, step)?
    };
    // Облако подтвердило каждый файл. Только теперь трогаем оригинал, и только через Корзину.
    if let Some((before, _)) = &parcel {
        // Папку могли менять, пока архив отправлялся: тогда в облаке старая версия, а здесь новая.
        if pack::look(src)? != *before || in_use(path).is_err() {
            return Err("cloud.kept_changed".into());
        }
    } else if plan.pack && in_use(path).is_err() {
        return Err("cloud.kept_changed".into());
    }
    clean::same_object(path, ino)?;
    let back = clean::trash(path)?;
    tidy::log(s, "cloud", &[Outcome::new(path, size, Ok(back))]);
    if let Some((_, p)) = parcel {
        let away = Away { place: place.id.clone(), at: m.to.clone(), id: m.id.clone(), sum: p.sum, plain: p.plain };
        let _ = s.history.lock().unwrap().set_away(path, &away);
    }
    s.engine.removed(&[path.to_string()]);
    m.released = m.released || cloud::release_all(&m.to);
    Ok(m)
}

fn through_folder(app: &AppHandle, path: &str, place: &Place, mut step: impl FnMut(&Progress)) -> Result<Moved, Msg> {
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
    cloud::send(path, &place.root, ask, || std::thread::sleep(Duration::from_secs(1)), || STOP.load(Acquire), step)
}

/// Возвращает выгруженное из архива в облаке на прежнее место. Архив в облаке остаётся.
pub fn bring_back(app: &AppHandle, s: &App, id: i64, mut step: impl FnMut(&Progress)) -> Result<(), Msg> {
    alone(|| {
        let list = s.history.lock().unwrap().removed(i64::MAX).map_err(Msg::os)?;
        let r = list.into_iter().find(|r| r.id == id && r.restored.is_none()).ok_or(Msg::new("journal.gone"))?;
        let away = r.away.ok_or(Msg::new("journal.gone"))?;
        let to = Path::new(&r.path);
        if to.symlink_metadata().is_ok() {
            return Err("journal.taken".into());
        }
        let stop = || STOP.load(Acquire);
        let room;
        let mut own = false;
        let file = if away.place == google::ID {
            let g = google::drive(&stop).ok_or(Msg::new("google.again"))?;
            room = Room::new(s);
            std::fs::create_dir_all(&room.0).map_err(Msg::os)?;
            let file = room.0.join("back.tar.gz");
            g.fetch(away.id.as_deref().ok_or("cloud.lost")?, &file, |sent, total, online| {
                step(&Progress { stage: "fetch", sent, total, files: 1, offline: !online, ..Default::default() });
            })?;
            file
        } else {
            let file = PathBuf::from(&away.at);
            let total = file.metadata().map_err(|_| "cloud.lost")?.len();
            let live = Live::default();
            loop {
                let part = cloud::bring(&file)?;
                if part >= 1.0 {
                    break;
                }
                own = true;
                if stop() {
                    return Err("cloud.cancelled".into());
                }
                let part = part.max(live.part(app, &file));
                step(&Progress { stage: "fetch", sent: (total as f64 * part) as u64, total, files: 1, note: cloud::trouble(&file.to_string_lossy()), ..Default::default() });
                std::thread::sleep(Duration::from_millis(500));
            }
            file
        };
        let mut said = std::time::Instant::now();
        pack::unpack(&file, to, &away, &stop, |stage, sent, total| {
            if stage == "unpack" || said.elapsed() > Duration::from_millis(100) {
                said = std::time::Instant::now();
                step(&Progress { stage, sent, total, files: 1, ..Default::default() });
            }
        })?;
        if own {
            // Скачивали только ради возврата: место снова освобождаем, архив остаётся в облаке.
            cloud::release(&file);
        }
        s.history.lock().unwrap().set_restored(id, safer_core::now()).map_err(Msg::os)
    })
}
