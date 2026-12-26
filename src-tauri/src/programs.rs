//! Установленные и запущенные программы.
use crate::state::App;
use objc2::AnyThread;
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSWorkspace};
use objc2_foundation::{NSDataBase64EncodingOptions, NSDictionary, NSPoint, NSRect, NSSize, NSString};
use safer_core::apps::{self, Piece};
use safer_core::clean::{self, Outcome};
use safer_core::junk::{Item, Kind};
use safer_core::msg::Msg;
use std::collections::HashMap;
use std::sync::Mutex;

/// Идентификаторы запущенных программ и их имена.
pub fn running() -> HashMap<String, String> {
    NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter_map(|a| Some((a.bundleIdentifier()?.to_string(), a.localizedName()?.to_string())))
        .collect()
}

/// Значок, который показывает Finder, картинкой для страницы. `key` это путь к программе, `folder` или `.расширение`.
pub fn icon(key: &str) -> Option<String> {
    objc2::rc::autoreleasepool(|_| {
        let all = NSWorkspace::sharedWorkspace();
        let image = match key.strip_prefix('.') {
            _ if key.starts_with('/') => all.iconForFile(&NSString::from_str(key)),
            #[allow(deprecated)]
            Some(ext) => all.iconForFileType(&NSString::from_str(ext)),
            #[allow(deprecated)]
            None => all.iconForFileType(&NSString::from_str("'fldr'")),
        };
        let mut rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(64.0, 64.0));
        // SAFETY: прямоугольник живёт до конца вызова, остальные параметры не заданы.
        let picture = unsafe { image.CGImageForProposedRect_context_hints(&mut rect, None, None) }?;
        let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &picture);
        // SAFETY: словарь свойств пустой, поэтому типы значений в нём не важны.
        let png = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
        Some(format!("data:image/png;base64,{}", png.base64EncodedStringWithOptions(NSDataBase64EncodingOptions(0))))
    })
}

/// Кеши и журналы открытых программ не трогаем: сначала программу надо закрыть.
pub fn mark_busy(items: &mut [Item]) {
    if items.iter().any(|i| i.kind == Kind::Worktree) {
        // Агент или сервер, который прямо сейчас работает внутри worktree.
        let dirs = safer_core::sys::working_dirs();
        for i in items.iter_mut().filter(|i| i.kind == Kind::Worktree) {
            let at = |d: &str| d == i.path || d.starts_with(&format!("{}/", i.path));
            i.busy = dirs.iter().find(|d| at(&d.0)).map(|d| d.1.clone());
        }
    }
    let live = running();
    for i in items.iter_mut().filter(|i| matches!(i.kind, Kind::AppCache | Kind::Logs)) {
        let name = i.path.rsplit('/').next().unwrap_or("");
        let by_id = live.get(name);
        i.busy = by_id.or_else(|| live.values().find(|n| n.eq_ignore_ascii_case(name))).cloned();
        i.picked &= i.busy.is_none();
    }
}

/// Папки кешей названы идентификаторами вроде com.tinyspeck.slackmacgap. Человеку показываем имя программы.
pub fn name_items(s: &App, items: &mut [Item]) {
    // Info.plist читаем заново, только когда приложений стало больше или меньше.
    static NAMES: Mutex<(usize, Option<HashMap<String, String>>)> = Mutex::new((0, None));
    let paths: Vec<String> = {
        let t = s.engine.tree.read().unwrap();
        apps::bundles(&t, &s.home).into_iter().map(|i| t.path(i)).collect()
    };
    let mut names = NAMES.lock().unwrap();
    if names.1.is_none() || names.0 != paths.len() {
        let read = paths.iter().filter_map(|p| Some((info(p)?.0, shown(p)))).collect();
        *names = (paths.len(), Some(read));
    }
    let Some(map) = &names.1 else { return };
    for i in items.iter_mut().filter(|i| matches!(i.kind, Kind::AppCache | Kind::Logs)) {
        // У обновлений и помощников к идентификатору дописан хвост: com.acme.app.ShipIt.
        let found = map.get(&i.title).or_else(|| map.get(i.title.trim_end_matches(".ShipIt")));
        if let Some(n) = found {
            i.title = n.clone();
            i.what.args.insert("name", n.clone());
        }
    }
}

/// Имя файла: его человек видит в Finder.
fn shown(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).trim_end_matches(".app").to_string()
}

/// Идентификатор и имя из Info.plist.
fn info(path: &str) -> Option<(String, String)> {
    let file = NSString::from_str(&format!("{path}/Contents/Info.plist"));
    // Ключи Info.plist всегда строки, а тип значений проверяется ниже.
    #[allow(deprecated)]
    let d = unsafe { NSDictionary::<NSString>::dictionaryWithContentsOfFile(&file) }?;
    let get = |k: &str| {
        let v = d.objectForKey(&NSString::from_str(k))?;
        v.downcast_ref::<NSString>().map(|s| s.to_string())
    };
    Some((get("CFBundleIdentifier")?, get("CFBundleName").filter(|n| !n.is_empty()).unwrap_or_else(|| shown(path))))
}

#[derive(serde::Serialize)]
pub struct Row {
    #[serde(flatten)]
    app: apps::App,
    running: bool,
}

struct Found {
    app: apps::App,
    ino: u64,
    pieces: Vec<Piece>,
}

fn all(s: &App) -> Vec<Found> {
    let t = s.engine.tree.read().unwrap();
    let list: Vec<(u32, String, String, String)> = apps::bundles(&t, &s.home)
        .into_iter()
        .filter_map(|i| {
            let path = t.path(i);
            let (id, name) = info(&path)?;
            Some((i, path, id, name))
        })
        .collect();
    list.iter()
        .filter(|a| apps::removable(&a.2))
        .map(|(i, path, id, name)| {
            let others: Vec<(String, String)> =
                list.iter().filter(|o| o.0 != *i).map(|o| (o.2.clone(), o.3.clone())).collect();
            let pieces = apps::existing(&t, apps::pieces(&s.home, id, name, &others));
            let n = &t.nodes[*i as usize];
            let app = apps::App {
                path: path.clone(),
                name: shown(path),
                id: id.clone(),
                size: n.size,
                data: pieces.iter().map(|p| p.size).sum(),
                mtime: n.mtime,
            };
            Found { app, ino: n.ino, pieces }
        })
        .collect()
}

pub fn list(s: &App) -> Vec<Row> {
    let live = running();
    let mut v: Vec<Row> =
        all(s).into_iter().map(|f| Row { running: live.contains_key(&f.app.id), app: f.app }).collect();
    v.sort_by_key(|r| std::cmp::Reverse(r.app.size + r.app.data));
    v
}

pub fn pieces(s: &App, path: &str) -> Result<Vec<Piece>, Msg> {
    all(s).into_iter().find(|f| f.app.path == path).map(|f| f.pieces).ok_or(Msg::new("err.gone"))
}

/// Переносит приложение и выбранные остатки в Корзину. Список остатков считается заново:
/// удалить можно только то, что действительно относится к этому приложению.
pub fn uninstall(s: &App, path: &str, also: &[String]) -> Result<Vec<Outcome>, Msg> {
    let f = all(s).into_iter().find(|f| f.app.path == path).ok_or(Msg::new("err.gone"))?;
    if running().contains_key(&f.app.id) {
        return Err(Msg::new("err.running").with("name", &f.app.name));
    }
    apps::check_app(path, &s.home, f.ino)?;
    let shield = s.shield();
    // Если само приложение не удалилось, его данные остаются на месте.
    let back = clean::trash(path)?;
    let mut out = vec![Outcome::new(path, f.app.size, Ok(back))];
    for p in f.pieces.iter().filter(|p| also.contains(&p.path)) {
        // Программа уже закрыта, а её данные человек отметил сам. Защищённые папки не отдаём и здесь.
        let done = shield.place(&p.path, &s.home).map_or(Ok(()), Err)
            .and_then(|_| clean::check_path(&p.path, &s.home))
            .and_then(|_| clean::trash(&p.path));
        out.push(Outcome::new(&p.path, p.size, done.map_err(Into::into)));
    }
    let gone: Vec<String> = out.iter().filter(|o| o.error.is_none()).map(|o| o.path.clone()).collect();
    s.engine.removed(&gone);
    crate::tidy::log(s, "app", &out);
    Ok(out)
}
