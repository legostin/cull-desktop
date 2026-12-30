//! Выгрузка в облако: несколько сразу, у каждой свой ход и своя отмена.
use crate::state::App;
use crate::{google, i18n, tidy};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2_foundation::{NSProgress, NSString, NSURL};
use safer_core::clean::{self, Outcome};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::PathBuf;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};
use safer_core::cloud::{self, Copy, Moved, Place, Plan, Progress, Sent};
use safer_core::guard::{inside, Guard, How};
use safer_core::msg::Msg;
use safer_core::pack::{self, Away};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use std::time::Duration;

/// Столько папок упаковываем одновременно: дальше диск только мешает сам себе. Отправка очереди не ждёт.
const PACKERS: usize = 2;

/// Одна выгрузка или возврат. Живёт здесь, а не в окне, поэтому окно можно закрыть и открыть снова.
pub struct Job {
    id: u32,
    /// Имя записи и папки с архивом: в отличие от номера, не повторяется после перезапуска.
    key: String,
    path: String,
    back: bool,
    stop: AtomicBool,
    now: Mutex<(Progress, Option<End>)>,
}

#[derive(Serialize, Clone)]
pub struct End {
    error: Option<Msg>,
    /// Копия облака больше не занимает место на этом Mac.
    released: bool,
}

/// Что видит окно.
#[derive(Serialize, Clone)]
pub struct View {
    id: u32,
    path: String,
    back: bool,
    end: Option<End>,
    #[serde(flatten)]
    now: Progress,
}

impl Job {
    fn view(&self) -> View {
        let now = self.now.lock().unwrap();
        View { id: self.id, path: self.path.clone(), back: self.back, now: now.0.clone(), end: now.1.clone() }
    }
    fn stopped(&self) -> bool {
        self.stop.load(Acquire)
    }
    fn on(&self) -> bool {
        self.now.lock().unwrap().1.is_none()
    }
    fn step(&self, app: &AppHandle, p: &Progress) {
        self.now.lock().unwrap().0 = p.clone();
        let _ = app.emit("offload", self.view());
    }
}

static JOBS: Mutex<Vec<Arc<Job>>> = Mutex::new(Vec::new());
static NEXT: AtomicU32 = AtomicU32::new(1);
static PACKING: Mutex<usize> = Mutex::new(0);

/// Начатая выгрузка на диске: по ней программа продолжит после перезапуска.
#[derive(Serialize, Deserialize, Clone, Default)]
struct Kept {
    key: String,
    path: String,
    place: String,
    folder: bool,
    sure: Vec<String>,
    /// Готовый и проверенный архив.
    #[serde(default)]
    pack: Option<Ready>,
    /// Копия в папке облака.
    #[serde(default)]
    copy: Option<Copy>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Ready {
    sum: String,
    len: u64,
    plain: bool,
    /// Отпечаток папки, из которой он собран.
    mark: String,
}

static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());

/// Меняет список начатых выгрузок и сразу записывает его.
fn keep(s: &App, f: impl FnOnce(&mut Vec<Kept>)) {
    let mut v = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut v);
    let _ = s.history.lock().unwrap().set("uploads", &serde_json::to_string(&*v).unwrap_or_default());
}
fn note(s: &App, key: &str, f: impl FnOnce(&mut Kept)) {
    keep(s, |v| {
        if let Some(k) = v.iter_mut().find(|k| k.key == key) {
            f(k);
        }
    });
}

/// Место среди тех, кто сейчас упаковывает.
struct Turn;
impl Turn {
    fn wait(job: &Job, mut step: impl FnMut()) -> Result<Turn, Msg> {
        loop {
            {
                let mut n = PACKING.lock().unwrap();
                if *n < PACKERS {
                    *n += 1;
                    return Ok(Turn);
                }
            }
            if job.stopped() {
                return Err("cloud.cancelled".into());
            }
            step();
            std::thread::sleep(Duration::from_millis(300));
        }
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        *PACKING.lock().unwrap() -= 1;
    }
}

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
            if !google::ON {
                v.retain(|p| p.id == "icloud");
                return v;
            }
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
    JOBS.lock().unwrap().iter().any(|j| j.on())
}

pub fn list() -> Vec<View> {
    JOBS.lock().unwrap().iter().map(|j| j.view()).collect()
}

pub fn stop(id: u32) {
    if let Some(j) = JOBS.lock().unwrap().iter().find(|j| j.id == id) {
        j.stop.store(true, Release);
    }
}

/// Человек прочитал итог и убрал его.
pub fn dismiss(id: u32) {
    JOBS.lock().unwrap().retain(|j| j.id != id || j.on());
}

fn start(path: &str, back: bool) -> Result<Arc<Job>, Msg> {
    begin(path, back, None)
}
/// `key`: имя записи, если выгрузка продолжается после перезапуска.
fn begin(path: &str, back: bool, key: Option<&str>) -> Result<Arc<Job>, Msg> {
    let mut jobs = JOBS.lock().unwrap();
    // Папка и то, что внутри неё, не могут уезжать порознь.
    if jobs.iter().any(|j| j.on() && (inside(path, &j.path) || inside(&j.path, path))) {
        return Err("cloud.busy".into());
    }
    // Прошлый итог той же папки больше не нужен.
    jobs.retain(|j| j.path != path);
    let first = if key.is_some() { "wake" } else if back { "fetch" } else { "copy" };
    let now = Mutex::new((Progress { stage: first, ..Default::default() }, None));
    let id = NEXT.fetch_add(1, Relaxed);
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let job = Arc::new(Job { id, key: key.map_or_else(|| format!("{since}-{id}"), String::from), path: path.into(), back, stop: AtomicBool::new(false), now });
    jobs.push(job.clone());
    Ok(job)
}

/// Ведёт работу до конца. Итог остаётся в списке, даже если внутри случилась паника.
fn follow(app: &AppHandle, job: &Job, f: impl FnOnce() -> Result<bool, Msg>) {
    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err(Msg::os("panic")));
    let end = match out {
        Ok(released) => End { error: None, released },
        Err(e) => End { error: Some(e), released: false },
    };
    job.now.lock().unwrap_or_else(|e| e.into_inner()).1 = Some(end);
    let _ = app.emit("offload", job.view());
}

/// `folder`: человек выбрал обычную папку вместо архива. `sure`: предупреждения, которые он уже прочитал.
pub fn run(app: &AppHandle, s: &App, path: &str, place: &str, folder: bool, sure: &[String]) -> Result<(), Msg> {
    let job = start(path, false)?;
    let k = Kept { key: job.key.clone(), path: path.into(), place: place.into(), folder, sure: sure.to_vec(), ..Default::default() };
    keep(s, |v| v.push(k.clone()));
    finish(app, s, &job, k);
    Ok(())
}

fn finish(app: &AppHandle, s: &App, job: &Job, k: Kept) {
    follow(app, job, || {
        let sending = Cell::new(false);
        let out = go(app, s, job, &k, &sending);
        // До отправки дело не дошло, а от прошлого запуска в облаке осталась копия: убираем её, раз оригинал на месте.
        if let (Err(_), false, Some(c), true) = (&out, sending.get(), &k.copy, Path::new(&k.path).symlink_metadata().is_ok()) {
            c.erase();
        }
        out.map(|m| m.released)
    });
    keep(s, |v| v.retain(|x| x.key != k.key));
}

fn rooms(s: &App) -> PathBuf {
    Path::new(&s.home).join("Library/Caches/app.spacesafer.desktop/pack")
}

/// При запуске: продолжает выгрузки, которые прервал выход из программы или перезагрузка.
pub fn resume(app: &AppHandle, s: &Arc<App>) {
    let old: Vec<Kept> = serde_json::from_str(&s.setting("uploads", "[]")).unwrap_or_default();
    // Недоделанные архивы больше ни к чему, готовые пригодятся.
    for e in std::fs::read_dir(rooms(s)).into_iter().flatten().flatten() {
        if !old.iter().any(|k| k.pack.is_some() && e.file_name() == k.key.as_str()) {
            let _ = clean::erase(&e.path().to_string_lossy());
        }
    }
    *KEPT.lock().unwrap() = old.clone();
    for k in old {
        // Архив лежит в папке с прежним именем, поэтому имя записи сохраняем.
        let Ok(job) = begin(&k.path, false, Some(&k.key)) else {
            keep(s, |v| v.retain(|x| x.key != k.key));
            continue;
        };
        let (app, s) = (app.clone(), s.clone());
        std::thread::spawn(move || {
            job.step(&app, &Progress { stage: "wake", ..Default::default() });
            // Сначала нужна карта диска, а сразу после входа в систему ещё и само облако.
            let since = std::time::Instant::now();
            while !job.stopped() && (!s.engine.ready() || s.engine.scanning.load(Acquire) || (since.elapsed().as_secs() < 120 && !places(&s).iter().any(|p| p.id == k.place))) {
                std::thread::sleep(Duration::from_millis(500));
            }
            finish(&app, &s, &job, k);
            let _ = app.emit("changed", ());
        });
    }
}

/// Место для архива, пока он не уехал. Внутри бывают ключи из .env, поэтому папка закрыта от других людей.
struct Room(PathBuf);
impl Room {
    fn new(s: &App, job: &Job) -> Room {
        Room(rooms(s).join(&job.key))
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

/// Архив от прошлого запуска, если папка с тех пор не менялась, а сам он цел.
fn ready(k: &Kept, room: &Room, before: &pack::Look, stop: &dyn Fn() -> bool) -> Option<pack::Packed> {
    let r = k.pack.as_ref().filter(|r| r.mark == before.mark())?;
    let mut name = Path::new(&k.path).file_name()?.to_os_string();
    name.push(".tar.gz");
    let file = room.0.join(name);
    (pack::sum(&file, stop).ok()? == (r.sum.clone(), r.len)).then(|| pack::Packed { file, len: r.len, sum: r.sum.clone(), plain: r.plain })
}

fn go(app: &AppHandle, s: &App, job: &Job, k: &Kept, sending: &Cell<bool>) -> Result<Moved, Msg> {
    let (place, folder, sure) = (k.place.as_str(), k.folder, &k.sure);
    if job.stopped() {
        drop(Room::new(s, job));
        return Err("cloud.cancelled".into());
    }
    let path = job.path.as_str();
    let step = |p: &Progress| job.step(app, p);
    let steps = |stage, sent, total| Progress { stage, sent, total, files: 1, ..Default::default() };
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
    if !packed && k.copy.is_none() && place.free.is_some_and(|f| f < size) {
        return Err("cloud.no_room".into());
    }
    let src = Path::new(path);
    let room;
    let mut what = path.to_string();
    let mut parcel = None;
    if packed {
        room = Room::new(s, job);
        let turn = Turn::wait(job, || step(&steps("queue", 0, 0)))?;
        if k.pack.is_some() {
            step(&steps("check", 0, 0));
        }
        let before = pack::look(src)?;
        let old = ready(k, &room, &before, &|| job.stopped());
        if job.stopped() {
            return Err("cloud.cancelled".into());
        }
        if old.is_none() {
            step(&steps("pack", 0, size));
        }
        let mut said = std::time::Instant::now();
        let p = match old {
            Some(p) => p,
            None => pack::pack(src, &before, &room.0, &|| job.stopped(), |stage, sent, total| {
                if said.elapsed() > Duration::from_millis(100) {
                    said = std::time::Instant::now();
                    step(&steps(stage, sent, total));
                }
            })?,
        };
        note(s, &job.key, |k| k.pack = Some(Ready { sum: p.sum.clone(), len: p.len, plain: p.plain, mark: before.mark() }));
        drop(turn);
        if place.free.is_some_and(|f| f < p.len) {
            return Err("cloud.no_room".into());
        }
        what = p.file.to_string_lossy().into_owned();
        parcel = Some((before, p));
    }
    sending.set(true);
    let mut m = if place.id == google::ID {
        let stop = || job.stopped();
        google::drive(&stop).ok_or(Msg::new("google.again"))?.send(&what, step)?
    } else {
        through_folder(app, s, job, k.copy.clone(), &what, &place, step)?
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

fn through_folder(app: &AppHandle, s: &App, job: &Job, old: Option<Copy>, path: &str, place: &Place, mut step: impl FnMut(&Progress)) -> Result<Moved, Msg> {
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
    let made = |c: &Copy| note(s, &job.key, |k| k.copy = Some(c.clone()));
    cloud::send_on(path, &place.root, old, made, ask, || std::thread::sleep(Duration::from_secs(1)), || job.stopped(), step)
}

/// Возвращает выгруженное из архива в облаке на прежнее место. Архив в облаке остаётся.
pub fn bring_back(app: &AppHandle, s: &App, id: i64) -> Result<(), Msg> {
    let list = s.history.lock().unwrap().removed(i64::MAX).map_err(Msg::os)?;
    let r = list.into_iter().find(|r| r.id == id && r.restored.is_none()).ok_or(Msg::new("journal.gone"))?;
    let away = r.away.ok_or(Msg::new("journal.gone"))?;
    let job = start(&r.path, true)?;
    let step = |p: &Progress| job.step(app, p);
    follow(app, &job, || {
        let to = Path::new(&r.path);
        if to.symlink_metadata().is_ok() {
            return Err("journal.taken".into());
        }
        let stop = || job.stopped();
        let room;
        let mut own = false;
        let file = if away.place == google::ID {
            let g = google::drive(&stop).ok_or(Msg::new("google.again"))?;
            room = Room::new(s, &job);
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
        s.history.lock().unwrap().set_restored(id, safer_core::now()).map_err(Msg::os)?;
        Ok(false)
    });
    Ok(())
}
