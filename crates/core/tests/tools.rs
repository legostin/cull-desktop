//! Docker, симуляторы, давность и поиск: на вымышленных ответах программ и своих папках.
use safer_core::{age::Age, clean, docker, guard::{Guard, Shield}, junk::*, now, run, scan, search, simulators};
use serde_json::json;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::sync::{Arc, Mutex};

const G: u64 = 1_000_000_000;

fn df() -> serde_json::Value {
    json!({
        "BuildCache": [
            {"ID": "a", "InUse": false, "Shared": false, "Size": 2 * G, "LastUsedAt": "2026-11-01T10:00:00.5Z"},
            {"ID": "b", "InUse": true, "Shared": false, "Size": 7 * G},
            {"ID": "c", "InUse": false, "Shared": true, "Size": 5 * G}],
        "Images": [
            {"Id": "sha256:aaaaaaaaaaaaaaaa", "RepoTags": ["app:1", "app:latest"], "Containers": 0, "Size": 3 * G, "SharedSize": G, "Created": 1_700_000_000},
            {"Id": "sha256:bbbbbbbbbbbbbbbb", "RepoTags": ["db:16"], "Containers": 1, "Size": G, "SharedSize": 0, "Created": 1},
            {"Id": "sha256:cccccccccccccccc", "RepoTags": ["<none>:<none>"], "Containers": 0, "Size": G, "SharedSize": -1, "Created": 1_700_000_000},
            {"Id": "sha256:dddddddddddddddd", "RepoTags": null, "Containers": -1, "Size": G, "SharedSize": 0, "Created": 1}],
        "Volumes": [{"Name": "pgdata", "CreatedAt": "2025-01-01T00:00:00Z", "UsageData": {"Size": 4 * G, "RefCount": 0}}]
    })
}

#[test]
fn dates_are_read() {
    assert_eq!(run::moment("1971-01-01T00:00:00Z"), 31_536_000);
    assert_eq!(run::moment("2026-12-29T16:41:18Z"), 1_798_562_478);
    assert_eq!(run::moment("2024-02-29T00:00:00.123+05:00"), 1_709_164_800);
    assert_eq!((run::moment("0001-01-01T00:00:00Z"), run::moment("")), (0, 0));
}

#[test]
fn docker_offers_only_the_unused() {
    let v = docker::read(&df(), |_| 1_750_000_000);
    let get = |p: &str| v.iter().find(|i| i.path.contains(p));
    assert_eq!(get("cache").unwrap().size, 2 * G);
    let app = get("aaaa").unwrap();
    assert_eq!((app.size, app.level, app.mtime, app.title.as_str()), (2 * G, Level::Review, 1_750_000_000, "app:1"));
    assert_eq!(get("cccc").unwrap().level, Level::Safe);
    assert!(get("bbbb").is_none(), "образ занят контейнером");
    assert!(get("dddd").is_none(), "движок не посчитал контейнеры");
    assert_eq!(get("pgdata").unwrap().level, Level::Blocked);
    assert!(v.iter().all(|i| !i.picked));
}

/// Движок Docker, который ничего не удаляет, а только записывает, о чём его просили.
fn engine(home: &str) -> Arc<Mutex<Vec<String>>> {
    let dir = format!("{home}/.docker/run");
    std::fs::create_dir_all(&dir).unwrap();
    let l = UnixListener::bind(format!("{dir}/docker.sock")).unwrap();
    let log = Arc::new(Mutex::new(vec![]));
    let said = log.clone();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            let mut b = [0u8; 4096];
            let n = s.read(&mut b).unwrap_or(0);
            let line = String::from_utf8_lossy(&b[..n]).lines().next().unwrap_or("").replace(" HTTP/1.1", "");
            if line.is_empty() {
                continue; // проверяли только, жив ли сокет
            }
            let body = if line.contains("/system/df") { df().to_string() } else { "{}".into() };
            said.lock().unwrap().push(line);
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    log
}

#[test]
fn docker_removes_by_name_and_never_volumes() {
    let d = tempfile::Builder::new().prefix("sd").tempdir_in("/tmp").unwrap();
    let home = d.path().to_string_lossy().into_owned();
    let log = engine(&home);
    let items = docker::read(&df(), |_| 0);
    let guard = Guard::new(&home, Shield::default());
    let run = |forever| clean::clean(&items, &guard, forever, &HashMap::new(), |_, _| {});
    let soft = run(false);
    assert!(soft.iter().all(|o| o.error.is_some()), "в Корзину это не отправить");
    assert!(log.lock().unwrap().is_empty());
    let out = run(true);
    let failed: Vec<_> = out.iter().filter(|o| o.error.is_some()).map(|o| o.path.as_str()).collect();
    assert_eq!(failed, ["docker:volume/pgdata"]);
    let said: Vec<String> = log.lock().unwrap().iter().filter(|l| !l.starts_with("GET")).cloned().collect();
    assert_eq!(said, ["POST /v1.44/build/prune?all=true", "DELETE /v1.44/images/app:1", "DELETE /v1.44/images/app:latest", "DELETE /v1.44/images/sha256:cccccccccccccccc"]);
    assert_eq!(docker::remove("docker:image/sha256:bbbbbbbbbbbbbbbb", &home).unwrap_err().code, "err.docker_used");
    assert_eq!(docker::remove("docker:volume/pgdata", &home).unwrap_err().code, "err.protected");
}

#[test]
fn simulators_are_told_apart() {
    let dev = json!({"devices": {
        "com.apple.CoreSimulator.SimRuntime.iOS-26-5": [
            {"udid": "A", "name": "iPhone 18", "state": "Shutdown", "isAvailable": true, "dataPathSize": 2 * G, "lastBootedAt": "2026-10-01T00:00:00Z"},
            {"udid": "B", "name": "iPad", "state": "Booted", "isAvailable": true, "dataPathSize": G},
            {"udid": "E", "name": "Empty", "state": "Shutdown", "isAvailable": true, "dataPathSize": 1000}],
        "com.apple.CoreSimulator.SimRuntime.iOS-17-2": [{"udid": "C", "name": "iPhone 15", "state": "Shutdown", "isAvailable": false, "dataPathSize": G, "dataPath": "/x"}]}});
    let rt = json!({"R1": {"sizeBytes": 8 * G, "deletable": true, "runtimeIdentifier": "com.apple.CoreSimulator.SimRuntime.iOS-26-5"},
        "R2": {"sizeBytes": 8 * G, "deletable": false, "runtimeIdentifier": "x.iOS-18-0"}});
    let v = simulators::read(&dev, &rt, |_| 77);
    let get = |p: &str| v.iter().find(|i| i.path.ends_with(p));
    assert_eq!((get("/A").unwrap().title.as_str(), get("/A").unwrap().level), ("iPhone 18, iOS 26.5", Level::Review));
    assert!(get("/B").unwrap().busy.is_some());
    assert_eq!((get("/C").unwrap().level, get("/C").unwrap().mtime), (Level::Safe, 77));
    assert_eq!(get("/R1").unwrap().title, "iOS 26.5");
    assert!(get("/E").is_none() && get("/R2").is_none());
    assert_eq!(simulators::remove("simulator:device/all").unwrap_err().code, "err.path");
}

#[test]
fn age_hides_the_fresh() {
    let day = 86_400;
    let mut v = docker::read(&df(), |_| 0);
    v.truncate(3);
    let (a, b) = (now() - 10 * day, now() - 100 * day);
    (v[0].kind, v[0].mtime, v[0].picked) = (Kind::Artifact, a as u32, true);
    (v[1].kind, v[1].mtime, v[1].picked) = (Kind::Artifact, b as u32, true);
    (v[2].kind, v[2].mtime) = (Kind::Worktree, a as u32);
    let rule: Age = serde_json::from_str(r#"{"all":60,"kinds":{"worktree":7}}"#).unwrap();
    rule.apply(&mut v, now());
    assert_eq!(v.iter().map(|i| (i.young, i.picked)).collect::<Vec<_>>(), [(true, false), (false, true), (false, false)]);
    assert!(rule.young(Kind::Artifact, 0, now()) && !rule.young(Kind::Trash, 0, now()));
    let kept = safer_core::auto::choose(&v, &safer_core::auto::Auto { on: true, days: 7, free_gb: 0 }, 0, now());
    assert!(kept.iter().all(|i| !i.young));
    assert_eq!(serde_json::from_str::<Age>("{}").unwrap(), Age::default());
}

#[test]
fn search_finds_names_in_any_form() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path().canonicalize().unwrap().to_string_lossy().into_owned();
    std::fs::create_dir_all(format!("{r}/Проект Йога")).unwrap();
    // «й» двумя знаками, как её пишут некоторые программы.
    std::fs::write(format!("{r}/Проект Йога/Отпускной и\u{306}огурт BIG.bin"), vec![1u8; 2 << 20]).unwrap();
    let tag = format!("ssneedle{}", std::process::id());
    std::fs::write(format!("{r}/{tag}-One.txt"), b"x").unwrap();
    let t = scan::scan(&r, &Default::default(), 2, &Default::default());
    let q = |s: &str| search::tree(&t, s, 10).total;
    assert_eq!((q("йога"), q("ЙОГУРТ big"), q("big йога"), q("  ")), (1, 1, 0, 0));
    assert_eq!(q(&tag), 0, "мелкие файлы в дереве не живут");
    let mount = safer_core::tree::DATA_VOLUME;
    let at = std::time::Instant::now();
    let f = search::small(mount, &format!("{} one", tag.to_uppercase()), 10, |_| false, |_| {}, || false).unwrap();
    eprintln!("мелкие: {:?}", at.elapsed());
    assert_eq!(f.hits.iter().map(|h| h.path.clone()).collect::<Vec<_>>(), [format!("{r}/{tag}-One.txt")]);
}
