//! Docker, симуляторы, давность и поиск: на вымышленных ответах программ и своих папках.
use safer_core::{age::Age, capture, clean, docker, ollama, guard::{Guard, Shield}, junk::*, now, run, scan, search, simulators};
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
    let run = |forever| clean::clean(&items, &guard, forever, &HashMap::new(), |_, _| true);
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

#[test]
fn log_names() {
    for n in ["server.log", "Debug.LOG", "app.log.1", "app.log.2026-12-01", "npm.log.gz", "2026-run.log"] {
        assert!(is_log(n), "{n}");
    }
    // Данные LevelDB, Kafka и H2 называются похоже.
    for n in ["000123.log", "00000000000000000000.log", "server.log.db", "log", "blog", "catalog.json", "000123.log.1"] {
        assert!(!is_log(n), "{n}");
    }
}

#[test]
fn logs_outside_library_are_found_and_checked() {
    let d = tempfile::tempdir().unwrap();
    let h = d.path().canonicalize().unwrap().to_string_lossy().into_owned();
    let put = |p: &str| {
        let p = format!("{h}/{p}");
        std::fs::create_dir_all(std::path::Path::new(&p).parent().unwrap()).unwrap();
        std::fs::write(&p, vec![7u8; 6 << 20]).unwrap();
        p
    };
    for p in ["Library/Logs/App/a.log", "Library/Caches/x/b.log", "web/node_modules/x/c.log", "db/000007.log", "web/x.app/d.log"] {
        put(p);
    }
    let mine = put("web/server.log");
    let kept = put("web/keep.log");
    std::fs::write(format!("{h}/web/package.json"), "{}").unwrap();
    let git = |a: &[&str]| assert!(std::process::Command::new("git").arg("-C").arg(format!("{h}/web")).args(a).output().unwrap().status.success());
    git(&["init", "-q"]);
    std::fs::write(format!("{h}/web/.git/e.log"), vec![7u8; 6 << 20]).unwrap();
    git(&["add", "-f", "keep.log"]);
    let t = scan::scan(&h, &Default::default(), 2, &Default::default());
    let v = find(&t, &h, now());
    let logs: Vec<Item> = v.into_iter().filter(Item::log_file).collect();
    let mut names: Vec<_> = logs.iter().map(|i| i.path.clone()).collect();
    names.sort();
    assert_eq!(names, [kept.clone(), mine.clone()]);
    assert!(logs.iter().all(|i| !i.picked && i.level == Level::Review));
    assert!(big_files(&t, &h, now() + 200 * 86_400, 1, 90).iter().all(|i| !is_log(&i.title)));
    let guard = Guard::new(&h, Shield::default());
    let run = |sure: &HashMap<String, Vec<String>>| clean::clean(&logs, &guard, true, sure, |_, _| true);
    // Пока файл открыт, удалить его нельзя.
    let mut tail = std::process::Command::new("/usr/bin/tail").args(["-f", &mine]).stdout(std::process::Stdio::null()).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let code = |o: &[clean::Outcome], p: &str| o.iter().find(|o| o.path == p).unwrap().error.as_ref().map(|e| e.code.to_string());
    let out = run(&HashMap::new());
    assert_eq!((code(&out, &mine).as_deref(), code(&out, &kept).as_deref()), (Some("err.open"), Some("err.tracked_file")));
    tail.kill().unwrap();
    tail.wait().unwrap();
    assert!(std::path::Path::new(&mine).exists() && std::path::Path::new(&kept).exists());
    // Отдельные файлы вместо папок.
    let (files, _) = safer_core::slice::pieces(&t, &h, &["log".to_string()], 50, true);
    assert!(files.iter().all(|p| !p.dir) && files.iter().any(|p| p.path == mine));
}

/// Своя папка с моделями: две делят один файл.
fn ollama_home(h: &str) -> (String, String, String) {
    let root = format!("{h}/.ollama/models");
    let dir = format!("{root}/manifests/registry.ollama.ai/library/demo");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(format!("{root}/blobs")).unwrap();
    let hex = |c: &str| c.repeat(64);
    let put = |c: &str| {
        let p = format!("{root}/blobs/sha256-{}", hex(c));
        std::fs::write(&p, vec![1u8; 6 << 20]).unwrap();
        p
    };
    let (a, b, both) = (put("a"), put("b"), put("c"));
    for (tag, own) in [("one", "a"), ("two", "b")] {
        let v = json!({"config": {"digest": format!("sha256:{}", hex("c"))}, "layers": [{"digest": format!("sha256:{}", hex(own))}]});
        std::fs::write(format!("{dir}/{tag}"), v.to_string()).unwrap();
    }
    (a, b, both)
}

#[test]
fn ollama_keeps_shared_files() {
    let d = tempfile::tempdir().unwrap();
    let h = d.path().canonicalize().unwrap().to_string_lossy().into_owned();
    let (a, b, both) = ollama_home(&h);
    let there = |p: &str| std::path::Path::new(p).exists();
    let v = ollama::find(&h);
    let mut names: Vec<_> = v.iter().map(|i| i.title.as_str()).collect();
    names.sort();
    assert_eq!(names, ["demo:one", "demo:two"]);
    let one = v.iter().find(|i| i.title == "demo:one").unwrap().clone();
    assert!(one.direct() && one.size < 7 << 20, "общий файл в размер не входит");
    assert_eq!(ollama::remove("ollama:../../blobs", &h).unwrap_err().code, "err.gone");
    // Пока хоть один список не читается, лишних файлов не ищем.
    let bad = format!("{h}/.ollama/models/manifests/registry.ollama.ai/library/demo/bad");
    std::fs::write(&bad, "{}").unwrap();
    assert!(ollama::remove(&one.path, &h).is_err() && there(&a));
    std::fs::remove_file(&bad).unwrap();
    let guard = Guard::new(&h, Shield::default());
    assert!(clean::clean(&[one.clone()], &guard, false, &HashMap::new(), |_, _| true)[0].error.is_some() && there(&a));
    assert!(clean::clean(&[one], &guard, true, &HashMap::new(), |_, _| true)[0].error.is_none());
    assert!(!there(&a) && there(&b) && there(&both));
    ollama::remove(&ollama::find(&h)[0].path, &h).unwrap();
    assert!(!there(&b) && !there(&both));
}

#[test]
fn models_machines_dumps_and_captures() {
    let d = tempfile::tempdir().unwrap();
    let h = d.path().canonicalize().unwrap().to_string_lossy().into_owned();
    for p in [
        ".cache/huggingface/hub/models--acme--big--one/blobs/x", ".cache/huggingface/hub/datasets--acme--set/x", ".cache/huggingface/xet/x", ".cache/tool/x",
        ".lmstudio/models/acme/small/m.gguf", "Parallels/Win.pvm/disk", "VirtualBox VMs/Linux/disk", "Library/Group Containers/HUAQ24HBR6.dev.orbstack/data/data.img",
        "work/site.sql.gz", "work/dump.rdb", "Library/Application Support/x/seed.sql",
    ] {
        let p = format!("{h}/{p}");
        std::fs::create_dir_all(std::path::Path::new(&p).parent().unwrap()).unwrap();
        std::fs::write(p, vec![3u8; 6 << 20]).unwrap();
    }
    let v = find(&scan::scan(&h, &Default::default(), 2, &Default::default()), &h, now());
    let of = |k: Kind| { let mut n: Vec<_> = v.iter().filter(|i| i.kind == k).map(|i| i.title.clone()).collect(); n.sort(); n };
    assert_eq!(of(Kind::Model), ["acme/big--one", "acme/set", "acme/small"]);
    assert_eq!(of(Kind::DevCache), ["tool", "xet"]);
    assert_eq!(of(Kind::Vm), ["Linux, VirtualBox", "OrbStack", "Win, Parallels"]);
    assert_eq!(of(Kind::Dump), ["site.sql.gz"]);
    assert!(v.iter().filter(|i| matches!(i.kind, Kind::Model | Kind::Vm | Kind::Dump)).all(|i| !i.picked && i.level != Level::Safe));
    let guard = Guard::new(&h, Shield::default());
    let vm: Vec<Item> = v.iter().filter(|i| i.kind == Kind::Vm).cloned().collect();
    assert!(clean::clean(&vm, &guard, true, &HashMap::new(), |_, _| true).iter().all(|o| o.error.is_some()), "машины не удаляем никогда");
    assert!(std::path::Path::new(&format!("{h}/Parallels/Win.pvm/disk")).exists());

    let desk = format!("{h}/Desktop");
    std::fs::create_dir_all(&desk).unwrap();
    for (n, old, mark) in [("any name.png", true, true), ("photo.png", true, false), ("fresh.png", false, true), ("Запись экрана 1.mov", true, false), ("Запись экрана.txt", true, false)] {
        let p = format!("{desk}/{n}");
        std::fs::write(&p, vec![1u8; 5000]).unwrap();
        if mark {
            assert!(std::process::Command::new("/usr/bin/xattr").args(["-w", "com.apple.metadata:kMDItemIsScreenCapture", "1", &p]).status().unwrap().success());
        }
        if old {
            assert!(std::process::Command::new("/usr/bin/touch").args(["-t", "202601010000", &p]).status().unwrap().success());
        }
    }
    let mut c: Vec<_> = capture::find(&[desk.clone(), desk], &h, &["Запись экрана".to_string()], now()).into_iter().map(|i| i.title).collect();
    c.sort();
    assert_eq!(c, ["any name.png", "Запись экрана 1.mov"]);
}

#[test]
fn upload_goes_on_after_restart() {
    use safer_core::cloud::{self, Sent};
    use std::cell::RefCell;
    let d = tempfile::tempdir().unwrap();
    let h = d.path().canonicalize().unwrap().to_string_lossy().into_owned();
    let (src, root) = (format!("{h}/photos"), format!("{h}/cloud"));
    std::fs::create_dir_all(format!("{src}/in")).unwrap();
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(format!("{src}/a.bin"), vec![1u8; 100_000]).unwrap();
    std::fs::write(format!("{src}/in/b.bin"), vec![2u8; 100_000]).unwrap();
    // Программу убили посреди отправки: паника вместо отмены, поэтому копия остаётся.
    let killed = || {
        let notes = RefCell::new(vec![]);
        let run = std::panic::AssertUnwindSafe(|| cloud::send_on(&src, &root, None, |c| notes.borrow_mut().push(c.clone()), |_| Sent::Waiting(0.5), || panic!("выход"), || false, |_| {}));
        assert!(std::panic::catch_unwind(run).is_err());
        notes.into_inner()
    };
    let go = |old: &cloud::Copy, made: &mut usize| cloud::send_on(&src, &root, Some(old.clone()), |_| *made += 1, |_| Sent::Done, || {}, || false, |_| {}).unwrap();
    let names = || { let mut v: Vec<_> = std::fs::read_dir(std::path::Path::new(&root).join(cloud::FOLDER)).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect(); v.sort(); v };
    let v = killed();
    assert_eq!(v.len(), 2);
    let mut made = 0;
    assert_eq!(go(&v[1], &mut made).to, v[1].to);
    assert_eq!((made, names().len()), (0, 1), "готовую копию второй раз не делаем");
    std::fs::remove_dir_all(&v[1].to).unwrap();
    // Копия не закончена или оригинал изменился: заново, старая копия убрана.
    let v = killed();
    std::fs::remove_file(format!("{}/in/b.bin", v[0].to)).unwrap();
    assert_eq!(go(&v[0], &mut made).to, v[0].to);
    assert_eq!((made, names().len()), (2, 1));
    std::fs::remove_dir_all(&v[0].to).unwrap();
    let v = killed();
    std::fs::write(format!("{src}/a.bin"), vec![3u8; 90_000]).unwrap();
    let m = go(&v[1], &mut made);
    assert_eq!((made, std::fs::read(format!("{}/a.bin", m.to)).unwrap().len(), names().len()), (4, 90_000, 1));
    // На месте копии чужая папка: её не трогаем.
    std::fs::rename(&m.to, format!("{h}/was")).unwrap();
    std::fs::create_dir(&m.to).unwrap();
    std::fs::write(format!("{}/mine.txt", m.to), "x").unwrap();
    let again = go(&v[1], &mut made);
    v[1].erase();
    assert!(again.to != m.to && std::path::Path::new(&format!("{}/mine.txt", m.to)).exists());
}
