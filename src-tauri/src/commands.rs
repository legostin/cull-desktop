//! Что умеет окно. Тяжёлое уходит в отдельные потоки, чтобы интерфейс не ждал.
use crate::state::{self, FolderRule, Quiet, Shared};
use crate::{access, google, helper, i18n, look, notify, thumb, offload, programs, tidy, tray, update};
use safer_core::age::Age;
use safer_core::auto::Auto;
use safer_core::clean::{self, Outcome};
use safer_core::copies;
use safer_core::guard::{How, Shield};
use safer_core::dupes::{self as same, Group};
use safer_core::grow::{Growth, Rule};
use safer_core::history::{Forecast, Point, Removed, forecast};
use safer_core::junk::{self, Item, Level};
use safer_core::kind::{self, Repo, Share};
use safer_core::layout::{self, Rect};
use safer_core::msg::Msg;
use safer_core::search;
use safer_core::tree::F_DENIED;
use safer_core::{now, sys};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering::*;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_autostart::ManagerExt;

async fn heavy<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, Msg> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|_| Msg::new("err.internal"))
}

#[derive(Serialize)]
pub struct Status {
    disk: sys::DiskSpace,
    files: u32,
    outside: Vec<(&'static str, u64)>,
    scanned_at: i64,
    scanning: bool,
    ready: bool,
    full_access: bool,
    home: String,
    reclaim: u64,
    /// Без полного доступа Корзину не прочитать, тогда размера нет.
    trash: Option<u64>,
    forecast: Forecast,
    low: bool,
}

#[tauri::command]
pub async fn status(s: State<'_, Shared>) -> Result<Status, Msg> {
    let s = s.inner().clone();
    heavy(move || {
        s.find_junk(60);
        let files = s.engine.tree.read().nodes.first().map_or(0, |n| n.files);
        let disk = s.disk();
        let pts = s.history.lock().series("disk", now() - 14 * 86_400, 500).unwrap_or_default();
        Status {
            disk,
            files,
            outside: s.outside(),
            scanned_at: s.engine.scanned_at.load(Acquire),
            scanning: s.engine.scanning.load(Acquire),
            ready: s.engine.ready(),
            full_access: s.full_access.load(Acquire),
            home: s.home.clone(),
            reclaim: s.reclaim.load(Acquire),
            trash: trash_size(&s),
            forecast: forecast(&pts, disk.free),
            low: s.is_low(&disk),
        }
    })
    .await
}

#[derive(Serialize)]
pub struct Map {
    path: String,
    size: u64,
    rects: Vec<Rect>,
    outside: Vec<(&'static str, u64)>,
}

#[tauri::command]
pub async fn treemap(s: State<'_, Shared>, path: String, w: f32, h: f32) -> Result<Map, Msg> {
    let s = s.inner().clone();
    heavy(move || {
        let outside = s.outside();
        let found = s.junk.lock().1.clone();
        let t = s.engine.tree.read();
        // Папку могли удалить, пока на неё смотрели: показываем ближайшую живую.
        let mut p = path.as_str();
        let id = loop {
            if let Some(i) = t.find(p).filter(|&i| t.nodes[i as usize].is_dir()) {
                break i;
            }
            match p.rfind('/') {
                Some(c) if c > 0 => p = &p[..c],
                _ if t.nodes.is_empty() => return Err(Msg::new("err.not_ready")),
                _ => break 0,
            }
        };
        let marks: HashMap<u32, u8> = found
            .iter()
            .filter(|i| i.level != Level::Blocked)
            .filter_map(|i| t.find(&i.path).map(|n| (n, if i.level == Level::Safe { 2 } else { 1 })))
            .collect();
        let outside = if id == 0 { outside } else { vec![] };
        let shield = s.shield();
        let held = |i: u32| shield.as_ref().map_or(true, |s2| s2.name(t.name(i)).is_some() || s2.covers(&t.path(i), &s.home));
        Ok(Map {
            path: t.path(id),
            size: t.nodes[id as usize].size + outside.iter().map(|o| o.1).sum::<u64>(),
            rects: layout::treemap(&t, id, w.clamp(50.0, 8000.0), h.clamp(50.0, 8000.0), &marks, &outside, &held),
            outside,
        })
    })
    .await?
}

#[derive(Serialize)]
pub struct Child {
    name: String,
    size: u64,
    files: u32,
    mtime: u32,
    dir: bool,
    denied: bool,
}
#[derive(Serialize)]
pub struct Inside {
    kinds: Vec<Share>,
    children: Vec<Child>,
}

#[tauri::command]
pub async fn inside(s: State<'_, Shared>, path: String) -> Result<Inside, Msg> {
    let s = s.inner().clone();
    heavy(move || {
        let t = s.engine.tree.read();
        let id = t.find(&path).ok_or(Msg::new("err.gone"))?;
        let mut children: Vec<Child> = t
            .children(id)
            .map(|c| {
                let n = &t.nodes[c as usize];
                Child {
                    name: t.name(c).into(),
                    size: n.size,
                    files: n.files,
                    mtime: n.mtime,
                    dir: n.is_dir(),
                    denied: n.has(F_DENIED),
                }
            })
            .collect();
        children.sort_by_key(|c| std::cmp::Reverse(c.size));
        children.truncate(200);
        Ok(Inside { kinds: kind::breakdown(&t, id), children })
    })
    .await?
}

#[derive(Serialize)]
pub struct Slice {
    total: u64,
    pieces: Vec<safer_core::slice::Piece>,
}

/// Что стоит за одним цветом полоски на обзоре.
#[tauri::command]
pub async fn slice(s: State<'_, Shared>, kinds: Vec<String>, files: Option<bool>) -> Result<Slice, Msg> {
    let s = s.inner().clone();
    heavy(move || {
        let t = s.engine.tree.read();
        let (pieces, total) = safer_core::slice::pieces(&t, &s.home, &kinds, if files == Some(true) { 120 } else { 40 }, files == Some(true));
        Slice { total, pieces }
    })
    .await
}

/// Тома самой macOS и место, которое она освободит сама.
#[tauri::command]
pub async fn volumes(s: State<'_, Shared>) -> Result<(Vec<(&'static str, u64)>, u64), Msg> {
    let s = s.inner().clone();
    heavy(move || (sys::neighbours(&s.engine.root), sys::purgeable(&s.engine.root))).await
}

/// Папки, которые прочитать не удалось: сначала папки пользователя.
#[tauri::command]
pub async fn denied(s: State<'_, Shared>) -> Result<Vec<String>, Msg> {
    let s = s.inner().clone();
    heavy(move || {
        let t = s.engine.tree.read();
        let mut v = Vec::new();
        let mut stack = vec![0u32];
        while let Some(i) = stack.pop() {
            if t.nodes.get(i as usize).is_none() {
                break;
            }
            if t.nodes[i as usize].has(F_DENIED) {
                v.push(t.path(i));
            } else {
                stack.extend(t.children(i).filter(|&c| t.nodes[c as usize].is_dir()));
            }
        }
        v.sort_by_key(|p| (!p.starts_with(&s.home), p.matches('/').count(), p.clone()));
        v.truncate(60);
        v
    })
    .await
}

#[tauri::command]
pub async fn junk(s: State<'_, Shared>) -> Result<Vec<Item>, Msg> {
    let s = s.inner().clone();
    heavy(move || s.find_junk(10)).await
}

#[tauri::command]
pub async fn big_files(s: State<'_, Shared>) -> Result<Vec<Item>, Msg> {
    let s = s.inner().clone();
    heavy(move || {
        let mut v = junk::big_files(&s.engine.tree.read(), &s.home, now(), 500_000_000, 90);
        // Модель, образ машины или запись экрана уже показаны под своим именем.
        let known: std::collections::HashSet<String> = s.junk.lock().1.iter().map(|i| i.path.clone()).collect();
        v.retain(|i| !std::path::Path::new(&i.path).ancestors().any(|p| known.contains(p.to_string_lossy().as_ref())));
        s.age().apply(&mut v, now());
        v
    })
    .await
}

#[derive(Serialize)]
pub struct Direct {
    items: Vec<Item>,
    /// Docker установлен, но не запущен: сказать, что в нём лежит, нельзя.
    asleep: bool,
}

/// Docker и симуляторы: отдельно от остального, потому что отвечают они не сразу.
#[tauri::command]
pub async fn direct(s: State<'_, Shared>) -> Result<Direct, Msg> {
    let s = s.inner().clone();
    heavy(move || Direct {
        items: s.direct(),
        asleep: safer_core::docker::installed(&s.home) && safer_core::docker::socket(&s.home).is_none(),
    })
    .await
}

#[tauri::command]
pub fn set_age(app: AppHandle, s: State<'_, Shared>, age: Age) -> Result<(), Msg> {
    s.store("age", &age.tidy())?;
    let _ = app.emit("changed", ());
    Ok(())
}

#[tauri::command]
pub async fn search(s: State<'_, Shared>, text: String) -> Result<search::Found, Msg> {
    let s = s.inner().clone();
    // Прежний поиск мелких файлов относился к другому слову.
    s.search.fetch_add(1, AcqRel);
    heavy(move || search::tree(&s.engine.tree.read(), &text, 500)).await
}

/// Файлы меньше мегабайта: идёт по всему каталогу диска, поэтому только по просьбе. Найденное приходит сразу.
#[tauri::command]
pub async fn search_small(app: AppHandle, s: State<'_, Shared>, text: String) -> Result<search::Found, Msg> {
    let s = s.inner().clone();
    let mine = s.search.fetch_add(1, AcqRel) + 1;
    heavy(move || {
        let closed = s.engine.skipped();
        let skip = |p: &str| closed.iter().any(|d| safer_core::guard::inside(p, d));
        search::small(&s.engine.root, &text, 500, skip, |hit| { let _ = app.emit("found", (mine, hit)); }, || s.search.load(Acquire) != mine).map_err(Msg::os)
    })
    .await?
}

#[tauri::command]
pub fn search_stop(s: State<'_, Shared>) {
    s.search.fetch_add(1, AcqRel);
}

/// Быстрый просмотр, как по пробелу в Finder.
#[tauri::command]
pub fn look(app: AppHandle, path: String) -> Result<(), Msg> {
    std::fs::symlink_metadata(&path).map_err(|_| "err.gone")?;
    look::toggle(&app, path);
    Ok(())
}

/// Причины отказа, которые человек прочитал и принял: коды по путям.
type Sure = std::collections::HashMap<String, Vec<String>>;

/// Удаляет только то, что само приложение нашло и показало.
#[tauri::command]
pub async fn clean(app: AppHandle, s: State<'_, Shared>, paths: Vec<String>, forever: bool, sure: Option<Sure>) -> Result<Vec<Outcome>, Msg> {
    let s = s.inner().clone();
    heavy(move || {
        let guard = s.guard()?;
        let hand = s.hand(true, true)?;
        let want: HashSet<&str> = paths.iter().map(String::as_str).collect();
        let mut items: Vec<Item> =
            s.junk.lock().1.iter().filter(|i| want.contains(i.path.as_str())).cloned().collect();
        // Среди этих находок только те, что окно уже показало: заново программы не спрашиваем.
        let direct: Vec<Item> = s.direct.lock().1.iter().filter(|i| want.contains(i.path.as_str())).cloned().collect();
        let names: HashMap<String, String> = direct.iter().map(|i| (i.path.clone(), format!("{}: {}", match i.kind { junk::Kind::Docker => "Docker", junk::Kind::Model => "Ollama", _ => "Simulator" }, i.title))).collect();
        items.extend(direct);
        programs::mark_busy(&mut items);
        // Сначала внешние папки: вложенные уйдут вместе с ними.
        items.sort_by_key(|i| i.path.len());
        let n = items.len();
        let out = clean::clean(&items, &guard, forever, &sure.unwrap_or_default(), |i, o| {
            // В журнале вместо внутреннего номера образа или устройства стоит его имя.
            let mut told = o.clone();
            if let Some(n) = names.get(&o.path) {
                told.path = n.clone();
            }
            tidy::log(&s, "clean", &told);
            let _ = app.emit("cleaning", (i, n, o.path.clone()));
            !s.leaving.load(Acquire)
        });
        let gone: Vec<String> = out.iter().filter(|o| o.error.is_none()).map(|o| o.path.clone()).collect();
        s.engine.removed(&gone);
        s.engine.removed(&[in_trash(&s)]);
        if !names.is_empty() {
            s.direct.lock().0 = 0;
        }
        drop(hand);
        s.find_junk(0);
        tray::update(&app, &s);
        let _ = app.emit("changed", ());
        Ok(out)
    })
    .await?
}

/// Удаление с карты: любая папка пользователя, но только в Корзину.
#[tauri::command]
pub async fn trash_path(app: AppHandle, s: State<'_, Shared>, path: String, sure: Option<Sure>) -> Result<Outcome, Msg> {
    let s = s.inner().clone();
    heavy(move || {
        clean::check_path(&path, &s.home)?;
        let (ino, size) = {
            let t = s.engine.tree.read();
            match t.find(&path) {
                Some(id) => (t.nodes[id as usize].ino, t.nodes[id as usize].size),
                // Мелких файлов в дереве нет, их нашёл поиск.
                None => {
                    use std::os::unix::fs::MetadataExt;
                    let m = std::fs::symlink_metadata(&path).map_err(|_| "err.gone")?;
                    (m.ino(), m.blocks() * 512)
                }
            }
        };
        clean::same_object(&path, ino)?;
        let sure = sure.unwrap_or_default();
        let guard = s.guard()?;
        let _hand = s.hand(false, true)?;
        let done = guard.check(&path, How::ALL, sure.get(&path).map_or(&[], |v| v)).and_then(|_| Ok(clean::trash(&path)?));
        let out = Outcome::new(&path, size, done);
        if out.error.is_none() {
            tidy::log(&s, "map", &out);
            s.engine.removed(&[path, in_trash(&s)]);
            let _ = app.emit("changed", ());
        }
        Ok(out)
    })
    .await?
}

fn in_trash(s: &Shared) -> String {
    format!("{}/.Trash/x", s.home)
}

fn trash_size(s: &Shared) -> Option<u64> {
    let t = s.engine.tree.read();
    let n = &t.nodes[t.find(&format!("{}/.Trash", s.home))? as usize];
    (!n.has(F_DENIED)).then_some(n.size)
}

#[derive(Serialize)]
pub struct Trashed {
    name: String,
    ino: u64,
    size: u64,
}

#[tauri::command]
pub async fn trash_list(s: State<'_, Shared>) -> Result<Vec<Trashed>, Msg> {
    let s = s.inner().clone();
    heavy(move || {
        let list = clean::trash_entries(&s.home)?;
        s.engine.removed(&[in_trash(&s)]);
        let t = s.engine.tree.read();
        let size = |name: &str| t.find(&format!("{}/.Trash/{name}", s.home)).map_or(0, |i| t.nodes[i as usize].size);
        let mut v: Vec<Trashed> = list.into_iter().map(|(name, ino)| Trashed { size: size(&name), name, ino }).collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.size));
        Ok(v)
    })
    .await?
}

/// Стирает навсегда. Окно перед этим показывает список и спрашивает подтверждение.
#[tauri::command]
pub async fn trash_empty(app: AppHandle, s: State<'_, Shared>, seen: Vec<(String, u64)>) -> Result<usize, Msg> {
    let s = s.inner().clone();
    heavy(move || {
        let hand = s.hand(true, true)?;
        let left = clean::empty_trash(&s.home, &seen);
        s.engine.removed(&[in_trash(&s)]);
        drop(hand);
        s.find_junk(0);
        tray::update(&app, &s);
        let _ = app.emit("changed", ());
        left
    })
    .await?
}

#[derive(Serialize)]
pub struct AgentRow {
    #[serde(flatten)]
    agent: safer_core::agents::Agent,
    day_ago: Option<u64>,
    points: Vec<Point>,
}

#[tauri::command]
pub async fn agents(s: State<'_, Shared>) -> Result<Vec<AgentRow>, Msg> {
    let s = s.inner().clone();
    heavy(move || {
        s.find_junk(60);
        let list = s.agents();
        let h = s.history.lock();
        list.into_iter()
            .map(|agent| {
                let key = format!("agent:{}", agent.id);
                let get = |days: i64, max| h.series(&key, now() - days * 86_400, max).unwrap_or_default();
                AgentRow { day_ago: get(1, 1000).first().map(|p| p.value), points: get(30, 200), agent }
            })
            .collect()
    })
    .await
}

#[tauri::command]
pub async fn apps(s: State<'_, Shared>) -> Result<Vec<programs::Row>, Msg> {
    let s = s.inner().clone();
    heavy(move || programs::list(&s)).await
}

#[tauri::command]
pub async fn app_pieces(s: State<'_, Shared>, path: String) -> Result<Vec<safer_core::apps::Piece>, Msg> {
    let s = s.inner().clone();
    heavy(move || programs::pieces(&s, &path)).await?
}

#[tauri::command]
pub async fn uninstall(app: AppHandle, s: State<'_, Shared>, path: String, also: Vec<String>) -> Result<Vec<Outcome>, Msg> {
    let s = s.inner().clone();
    heavy(move || {
        let out = programs::uninstall(&s, &path, &also)?;
        let _ = app.emit("changed", ());
        Ok(out)
    })
    .await?
}

#[tauri::command]
pub async fn cloud_places(s: State<'_, Shared>) -> Result<Vec<safer_core::cloud::Place>, Msg> {
    let s = s.inner().clone();
    heavy(move || offload::places(&s)).await
}

#[tauri::command]
pub async fn cloud_send(app: AppHandle, s: State<'_, Shared>, path: String, place: String, folder: bool, sure: Vec<String>) -> Result<(), Msg> {
    let s = s.inner().clone();
    heavy(move || {
        let out = offload::run(&app, &s, &path, &place, folder, &sure);
        let _ = app.emit("changed", ());
        out
    })
    .await?
}

/// Как поедет папка: архивом или как есть, и о чём предупредить.
#[tauri::command]
pub async fn cloud_check(s: State<'_, Shared>, path: String) -> Result<safer_core::cloud::Plan, Msg> {
    let s = s.inner().clone();
    heavy(move || offload::check(&s, &path)).await?
}

#[tauri::command]
pub async fn cloud_back(app: AppHandle, s: State<'_, Shared>, id: i64) -> Result<(), Msg> {
    let s = s.inner().clone();
    heavy(move || {
        let out = offload::bring_back(&app, &s, id);
        let _ = app.emit("changed", ());
        out
    })
    .await?
}

#[tauri::command]
pub async fn google_link() -> Result<Option<google::Link>, Msg> {
    if !google::ON {
        return Ok(None);
    }
    heavy(google::link).await.map(Some)
}

#[tauri::command]
pub async fn google_key(path: String) -> Result<(), Msg> {
    heavy(move || google::set_key(&path)).await?
}

#[tauri::command]
pub async fn google_connect() -> Result<(), Msg> {
    heavy(|| google::connect(&i18n::t("google.page", &[]))).await?
}

#[tauri::command]
pub fn google_cancel() {
    google::cancel();
}

#[tauri::command]
pub async fn google_forget() -> Result<(), Msg> {
    heavy(google::forget).await?
}

#[tauri::command]
pub fn cloud_stop(id: u32) {
    offload::stop(id);
}

/// Все выгрузки: окно могли закрыть и открыть, пока они идут.
#[tauri::command]
pub fn cloud_jobs() -> Vec<offload::View> {
    offload::list()
}

#[tauri::command]
pub fn cloud_dismiss(id: u32) {
    offload::dismiss(id);
}

#[tauri::command]
pub async fn changes(s: State<'_, Shared>, days: i64) -> Result<state::Changes, Msg> {
    let s = s.inner().clone();
    heavy(move || s.changes(days.clamp(1, 35))).await
}

#[tauri::command]
pub fn set_auto(s: State<'_, Shared>, rule: Auto) -> Result<(), Msg> {
    s.store("auto", &rule.tidy())
}

/// Сколько объектов и байт подходит под правило сейчас.
#[tauri::command]
pub async fn auto_preview(s: State<'_, Shared>, rule: Auto) -> Result<(usize, u64), Msg> {
    let s = s.inner().clone();
    heavy(move || {
        let v = tidy::preview(&s, &rule);
        (v.len(), v.iter().map(|i| i.size).sum())
    })
    .await
}

#[tauri::command]
pub async fn journal(s: State<'_, Shared>) -> Result<Vec<Removed>, Msg> {
    let s = s.inner().clone();
    heavy(move || s.history.lock().removed(500).map_err(Msg::os)).await?
}

#[tauri::command]
pub async fn restore(s: State<'_, Shared>, id: i64) -> Result<(), Msg> {
    let s = s.inner().clone();
    heavy(move || tidy::restore(&s, id)).await?
}

/// Результат прошлого поиска.
#[tauri::command]
pub fn dupes(s: State<'_, Shared>) -> Vec<Group> {
    s.dupes.lock().clone()
}

#[tauri::command]
pub async fn dupes_find(app: AppHandle, s: State<'_, Shared>) -> Result<Vec<Group>, Msg> {
    let s = s.inner().clone();
    heavy(move || {
        s.dupes_stop.store(false, Release);
        let _hurry = sys::Hurry::new();
        let sets = same::candidates(&s.engine.tree.read(), &s.home);
        let mut said = std::time::Instant::now();
        let v = same::find(&sets, || s.dupes_stop.load(Acquire), |read, total| {
            if said.elapsed().as_millis() > 150 {
                said = std::time::Instant::now();
                let _ = app.emit("dupes", (read, total));
            }
        })?;
        *s.dupes.lock() = v.clone();
        Ok(v)
    })
    .await?
}

#[tauri::command]
pub fn dupes_stop(s: State<'_, Shared>) {
    s.dupes_stop.store(true, Release);
}

#[tauri::command]
pub async fn dupes_trash(app: AppHandle, s: State<'_, Shared>, paths: Vec<String>) -> Result<Vec<Outcome>, Msg> {
    let s = s.inner().clone();
    heavy(move || {
        let guard = s.guard()?;
        let _hand = s.hand(false, true)?;
        let list = same::removable(&s.dupes.lock(), &paths)?;
        let out: Vec<Outcome> = list
            .into_iter()
            .take_while(|_| !s.leaving.load(Acquire))
            .map(|(c, size)| {
                let done = clean::check_path(&c.path, &s.home)
                    .map_err(Into::into)
                    .and_then(|_| guard.check(&c.path, How { names: true, ..Default::default() }, &[]))
                    .and_then(|_| Ok(clean::trash(&c.path)?));
                let o = Outcome::new(&c.path, size, done);
                tidy::log(&s, "dupes", &o);
                o
            })
            .collect();
        let gone: Vec<String> = out.iter().filter(|o| o.error.is_none()).map(|o| o.path.clone()).collect();
        s.engine.removed(&gone);
        let mut d = s.dupes.lock();
        d.iter_mut().for_each(|g| g.copies.retain(|c| !gone.contains(&c.path)));
        d.retain(|g| g.copies.len() > 1);
        drop(d);
        let _ = app.emit("changed", ());
        Ok(out)
    })
    .await?
}

#[tauri::command]
pub fn version(app: AppHandle) -> update::Version {
    update::version(&app)
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<update::Version, Msg> {
    update::check(&app).await?;
    Ok(update::version(&app))
}

#[tauri::command]
pub async fn update_install(app: AppHandle, s: State<'_, Shared>) -> Result<(), Msg> {
    let s = s.inner().clone();
    update::install(&app, &s).await
}

#[tauri::command]
pub fn reveal(path: String) -> Result<(), Msg> {
    std::process::Command::new("/usr/bin/open")
        .args(["-R", "--", &path])
        .status()
        .map_err(Msg::os)
        .and_then(|s| if s.success() { Ok(()) } else { Err(Msg::new("err.gone")) })
}

#[tauri::command]
pub async fn repos(s: State<'_, Shared>) -> Result<Vec<Repo>, Msg> {
    let s = s.inner().clone();
    heavy(move || kind::repos(&s.engine.tree.read(), &s.home)).await
}

#[tauri::command]
pub async fn history(s: State<'_, Shared>, key: String, days: i64) -> Result<Vec<Point>, Msg> {
    let s = s.inner().clone();
    heavy(move || {
        s.history.lock().series(&key, now() - days.clamp(1, 366) * 86_400, 400).map_err(Msg::os)
    })
    .await?
}

#[derive(Serialize)]
pub struct Folder {
    path: String,
    size: Option<u64>,
    day_ago: Option<u64>,
    rule: Option<FolderRule>,
    points: Vec<Point>,
}

#[tauri::command]
pub async fn folders(s: State<'_, Shared>, days: i64) -> Result<Vec<Folder>, Msg> {
    let s = s.inner().clone();
    heavy(move || {
        let list = s.history.lock().folders().map_err(Msg::os)?;
        let rules = s.folder_rules();
        Ok(list
            .into_iter()
            .map(|path| {
                let size = s.folder_size(&path);
                let h = s.history.lock();
                let points = h.series(&path, now() - days.clamp(1, 366) * 86_400, 200).unwrap_or_default();
                let day_ago = h
                    .series(&path, now() - 86_400, 1000)
                    .ok()
                    .and_then(|p| p.first().map(|p| p.value));
                Folder { rule: rules.get(&path).cloned(), path, size, day_ago, points }
            })
            .collect())
    })
    .await?
}

#[tauri::command]
pub async fn add_folder(app: AppHandle, s: State<'_, Shared>, path: String) -> Result<(), Msg> {
    let s = s.inner().clone();
    heavy(move || {
        let path = safer_core::tree::user_path(path.trim_end_matches('/')).to_string();
        let size = s.folder_size(&path).ok_or(Msg::new("err.not_on_disk"))?;
        let h = s.history.lock();
        h.add_folder(&path, now()).map_err(Msg::os)?;
        h.record(&path, now(), size).map_err(Msg::os)?;
        drop(h);
        tray::update(&app, &s);
        Ok(())
    })
    .await?
}

#[tauri::command]
pub fn remove_folder(app: AppHandle, s: State<'_, Shared>, path: String) -> Result<(), Msg> {
    s.history.lock().remove_folder(&path).map_err(Msg::os)?;
    let mut rules = s.folder_rules();
    if rules.remove(&path).is_some() {
        s.store("folder_rules", &rules)?;
    }
    tray::update(&app, &s);
    Ok(())
}

#[tauri::command]
pub async fn growth(s: State<'_, Shared>, days: i64) -> Result<(i64, Vec<Growth>), Msg> {
    let s = s.inner().clone();
    heavy(move || s.growth(days.clamp(1, 35), 300_000_000)).await
}

#[tauri::command]
pub async fn alerts(s: State<'_, Shared>) -> Result<Vec<(i64, serde_json::Value)>, Msg> {
    let s = s.inner().clone();
    heavy(move || {
        let v = s.history.lock().alerts(30).map_err(Msg::os)?;
        let t = s.engine.tree.read();
        // Размер берём нынешний: с момента уведомления папка могла измениться.
        let fresh = |j: String| {
            let mut j: serde_json::Value = serde_json::from_str(&j).ok()?;
            let size = t.find(j["growth"]["path"].as_str()?).map_or(0, |i| t.nodes[i as usize].size);
            j["growth"]["now"] = size.into();
            Some(j)
        };
        Ok(v.into_iter().filter_map(|(ts, j)| fresh(j).map(|j| (ts, j))).collect())
    })
    .await?
}

/// Где ещё есть копия и защищено ли это место. Спрашивают по одному, когда строка видна на экране.
#[tauri::command]
pub async fn copies(s: State<'_, Shared>, path: String) -> Result<(copies::Copies, Option<Msg>), Msg> {
    use std::os::unix::fs::MetadataExt;
    let s = s.inner().clone();
    heavy(move || {
        let known = {
            let t = s.engine.tree.read();
            t.find(&path).map(|i| t.nodes[i as usize].mtime as i64)
        };
        let m = std::fs::symlink_metadata(&path).map_err(|_| "err.gone")?;
        let newest = known.unwrap_or(0).max(m.mtime());
        let kept: Vec<copies::Kept> = s.history.lock().removed(i64::MAX).map_err(Msg::os)?
            .into_iter()
            .filter_map(|r| Some(copies::Kept { since: r.restored?, at: r.away?.at, path: r.path }))
            .collect();
        let shield = s.shield();
        let name = path.rsplit('/').next().unwrap_or(&path);
        let held = match shield {
            Ok(shield) => shield.place(&path, &s.home).or_else(|| shield.name(name).map(|c| Msg::new(c).with("name", name))),
            Err(e) => Some(e),
        };
        Ok((copies::of(&path, &s.home, newest, &kept), held))
    })
    .await?
}

#[tauri::command]
/// `anew`: прежний список не читается, человек это видел и сохраняет новый вместо него.
pub fn set_shield(app: AppHandle, s: State<'_, Shared>, shield: Shield, anew: Option<bool>) -> Result<(), Msg> {
    if let Err(e) = s.shield() {
        if anew != Some(true) {
            return Err(e);
        }
        let h = s.history.lock();
        if let Ok(Some(old)) = h.get("shield") {
            let _ = h.set("shield_lost", &old);
        }
    }
    s.store("shield", &shield.tidy())?;
    let _ = app.emit("changed", ());
    Ok(())
}

#[derive(Serialize)]
pub struct Settings {
    lang: String,
    theme: String,
    lang_now: &'static str,
    notify: bool,
    tray_title: bool,
    rule: Rule,
    quiet: Vec<Quiet>,
    shield: Shield,
    /// Список защищённых папок не прочитался, и `shield` здесь только стандартный.
    shield_lost: bool,
    low_gb: u64,
    auto: Auto,
    age: Age,
    update: bool,
    login: bool,
}

#[tauri::command]
pub fn settings(app: AppHandle, s: State<'_, Shared>) -> Settings {
    Settings {
        lang: s.setting("lang", "auto"),
        theme: s.setting("theme", "auto"),
        lang_now: i18n::current(),
        notify: s.setting("notify", "1") == "1",
        tray_title: s.setting("tray_title", "1") == "1",
        rule: s.rule(),
        quiet: s.quiet(),
        shield_lost: s.shield().is_err(),
        shield: s.shield().unwrap_or_default(),
        low_gb: s.low_gb(),
        auto: tidy::rule(&s),
        age: s.age(),
        update: s.setting("update", "1") == "1",
        login: app.autolaunch().is_enabled().unwrap_or(false),
    }
}

/// Тема всей программы, вместе с меню и рамкой окна. По умолчанию как в системе.
pub fn theme(app: &AppHandle, name: &str) {
    app.set_theme(match name {
        "light" => Some(tauri::Theme::Light),
        "dark" => Some(tauri::Theme::Dark),
        _ => None,
    });
}

/// Системный значок программы, папки или вида файла.
#[tauri::command(async)]
pub fn icon(key: String) -> Option<String> {
    programs::icon(&key)
}

/// Миниатюра фото, видео или обложка. Пусто, если показать нечего.
#[tauri::command]
pub async fn thumb(path: String, side: u32) -> Result<Option<String>, Msg> {
    heavy(move || thumb::make(&path, side.clamp(32, 512))).await
}

#[tauri::command]
pub fn set_setting(app: AppHandle, s: State<'_, Shared>, key: String, value: String) -> Result<Settings, Msg> {
    match key.as_str() {
        "login" => {
            let a = app.autolaunch();
            if value == "1" { a.enable() } else { a.disable() }.map_err(Msg::os)?;
        }
        "lang" | "theme" | "notify" | "tray_title" | "update" | "low_gb" => {
            s.history.lock().set(&key, &value).map_err(Msg::os)?;
            if key == "lang" {
                i18n::choose(&value);
            }
            if key == "theme" {
                theme(&app, &value);
            }
            if key == "notify" && value == "1" {
                notify::ask_permission();
            }
        }
        _ => return Err(Msg::os(key)),
    }
    tray::update(&app, &s);
    Ok(settings(app, s))
}

#[tauri::command]
pub fn rescan(app: AppHandle, s: State<'_, Shared>) {
    let s = s.inner().clone();
    std::thread::spawn(move || state::rescan(&app, &s));
}

/// Общее правило резкого роста.
#[tauri::command]
pub fn set_rule(s: State<'_, Shared>, rule: Rule) -> Result<(), Msg> {
    s.store("rule", &rule.tidy())
}

/// Правило одной папки. Без правила папка следует общему.
#[tauri::command]
pub fn set_folder_rule(s: State<'_, Shared>, path: String, rule: Option<FolderRule>) -> Result<(), Msg> {
    let mut all = s.folder_rules();
    match rule {
        Some(FolderRule::Own(r)) => all.insert(path, FolderRule::Own(r.tidy())),
        Some(r) => all.insert(path, r),
        None => all.remove(&path),
    };
    s.store("folder_rules", &all)
}

/// Не сообщать о росте папки: `days` дней, навсегда (0) или снова сообщать (None).
#[tauri::command]
pub fn set_quiet(s: State<'_, Shared>, path: String, days: Option<i64>) -> Result<(), Msg> {
    let path = safer_core::tree::user_path(path.trim_end_matches('/')).to_string();
    if path.is_empty() {
        return Err(Msg::new("err.not_on_disk"));
    }
    let mut all = s.quiet();
    all.retain(|q| q.path != path);
    if let Some(d) = days {
        let until = if d == 0 { 0 } else { now() + d.clamp(1, 365) * 86_400 };
        all.push(Quiet { path, until });
    }
    s.store("quiet", &all)
}

#[tauri::command]
pub fn open_access_settings(app: AppHandle) {
    helper::open(&app);
}

#[tauri::command]
pub async fn access(s: State<'_, Shared>) -> Result<access::Access, Msg> {
    let s = s.inner().clone();
    heavy(move || access::state(&s)).await
}

/// false: macOS не дала прочитать папку.
#[tauri::command]
pub async fn allow_folder(app: AppHandle, s: State<'_, Shared>, key: String) -> Result<bool, Msg> {
    let s = s.inner().clone();
    heavy(move || access::allow(&app, &s, &key)).await?
}

#[tauri::command]
pub fn folders_settings() {
    let page = "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders";
    let _ = std::process::Command::new("/usr/bin/open").arg(page).status();
}

#[tauri::command]
pub async fn install_app(app: AppHandle, s: State<'_, Shared>) -> Result<(), Msg> {
    let s = s.inner().clone();
    heavy(move || access::install(&app, &s)).await?
}

#[tauri::command]
pub fn restart_app(app: AppHandle, s: State<'_, Shared>) -> Result<(), Msg> {
    access::restart(&app, &s)
}

#[tauri::command]
pub fn close_helper(app: AppHandle) {
    if let Some(w) = app.get_webview_window("helper") {
        let _ = w.close();
    }
}

#[tauri::command]
pub fn drag_app(app: AppHandle, window: tauri::WebviewWindow) {
    helper::drag(&app, window);
}

/// Ошибки окна попадают в журнал процесса: иначе о них никто не узнает.
#[tauri::command]
pub fn ui_log(text: String) {
    let text: String = text.chars().take(500).collect();
    if text.starts_with("готово") { eprintln!("окно: {text}") } else { crate::fault::note(&format!("окно: {text}")) }
}
