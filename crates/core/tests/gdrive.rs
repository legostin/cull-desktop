//! Загрузка через API на поддельном сервере: настоящий Google здесь не участвует.
use safer_core::cloud::Progress;
use safer_core::gdrive::*;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default, Clone)]
struct Node {
    name: String,
    parent: String,
    dir: bool,
    data: Vec<u8>,
    time: String,
}
#[derive(Default)]
struct Google {
    nodes: BTreeMap<String, Node>,
    sessions: BTreeMap<String, (Node, usize)>,
    log: Vec<String>,
    /// Какую беду устроить и сколько раз.
    drop: usize,
    cut: usize,
    busy: usize,
    expire: usize,
    lose_session: usize,
    corrupt: bool,
    no_room: bool,
    revoked: bool,
    late_sums: usize,
    n: usize,
}

fn sum(kind: &str, d: &[u8]) -> String {
    let mut c = std::process::Command::new(if kind == "md5" { "/sbin/md5" } else { "/usr/bin/shasum" });
    if kind != "md5" { c.args(["-a", "256"]); } else { c.arg("-q"); }
    let mut c = c.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
    c.stdin.take().unwrap().write_all(d).unwrap();
    String::from_utf8(c.wait_with_output().unwrap().stdout).unwrap().split_whitespace().next().unwrap().into()
}

fn serve(c: &mut TcpStream, g: &Mutex<Google>, base: &str) -> Option<()> {
    let (mut head, mut b) = (Vec::new(), [0u8; 1]);
    while !head.ends_with(b"\r\n\r\n") {
        if c.read(&mut b).ok()? == 0 { return None; }
        head.push(b[0]);
    }
    let head = String::from_utf8(head).unwrap();
    let h = |k: &str| head.lines().find_map(|l| l.split_once(": ").filter(|x| x.0.eq_ignore_ascii_case(k)).map(|x| x.1.to_string()));
    let mut line = head.lines().next()?.split(' ');
    let (method, url) = (line.next()?.to_string(), line.next()?.to_string());
    let len: usize = h("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut body = vec![0u8; len];
    let mut g = g.lock().unwrap();
    // Обрыв посреди части: половина дошла, ответа нет.
    if method == "PUT" && g.drop > 0 && len > 1000 {
        g.drop -= 1;
        c.read_exact(&mut body[..len / 2]).ok()?;
        let s = g.sessions.get_mut(&url)?;
        s.0.data.extend(&body[..len / 2]);
        return None;
    }
    c.read_exact(&mut body).ok()?;
    let mut say = |status: &str, extra: &str, text: &str| {
        write!(c, "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len()).ok()
    };
    g.log.push(format!("{method} {}", url.split('?').next()?));
    if url == "/token" {
        let f = String::from_utf8(body).unwrap();
        if g.revoked { return say("400 Bad Request", "", r#"{"error":"invalid_grant"}"#); }
        g.n += 1;
        if f.contains("grant_type=authorization_code") {
            assert!(f.contains("code=c%2F1") && f.contains("code_verifier=") && f.contains("client_secret=s"));
            return say("200 OK", "", r#"{"access_token":"a","refresh_token":"r","expires_in":3599,"scope":"https://www.googleapis.com/auth/drive.file","token_type":"Bearer"}"#);
        }
        assert!(f.contains("refresh_token=r"));
        return say("200 OK", "", &format!(r#"{{"access_token":"a{}","expires_in":3599}}"#, g.n));
    }
    assert!(h("authorization").unwrap().starts_with("Bearer a"));
    if g.expire > 0 { g.expire -= 1; return say("401 Unauthorized", "", "{}"); }
    if g.busy > 0 { g.busy -= 1; return say("503 Service Unavailable", "", ""); }
    let show = |g: &Google, id: &str| {
        let d = &g.nodes[id].data;
        if g.late_sums > 0 { return format!(r#"{{"id":"{id}"}}"#); }
        let d = if g.corrupt { &b"x"[..] } else { d };
        format!(r#"{{"id":"{id}","sha256Checksum":"{}","md5Checksum":"{}"}}"#, sum("sha", d), sum("md5", d))
    };
    match (method.as_str(), url.split('?').next()?) {
        ("GET", "/api/about") => say("200 OK", "", r#"{"user":{"emailAddress":"a@example.com"},"storageQuota":{"limit":"100","usage":"30"}}"#),
        ("GET", "/api/files") => {
            let f = g.nodes.iter().find(|n| n.1.dir && n.1.name == "Cull Desktop").map_or(String::new(), |n| format!(r#"{{"id":"{}"}}"#, n.0));
            say("200 OK", "", &format!(r#"{{"files":[{f}]}}"#))
        }
        ("GET", p) => {
            g.late_sums = g.late_sums.saturating_sub(1);
            let id = p.rsplit('/').next()?;
            let Some(n) = g.nodes.get(id) else { return say("404 Not Found", "", "{}") };
            if url.ends_with("alt=media") {
                let from: usize = h("range")?.strip_prefix("bytes=")?.strip_suffix('-')?.parse().ok()?;
                let (all, rest) = (n.data.len(), n.data[from..].to_vec());
                write!(c, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{}/{all}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", all - 1, rest.len()).ok()?;
                // Обрыв на середине: остаток спросят отдельно.
                let cut = if g.cut > 0 { g.cut -= 1; rest.len() / 2 } else { rest.len() };
                return c.write_all(&rest[..cut]).ok();
            }
            if url.contains("size") {
                let t = format!(r#"{{"id":"{id}","size":"{}","trashed":false}}"#, n.data.len());
                return say("200 OK", "", &t);
            }
            let t = show(&g, id);
            say("200 OK", "", &t)
        }
        ("DELETE", p) => {
            let mut gone = vec![p.rsplit('/').next()?.to_string()];
            while let Some(id) = gone.pop() {
                g.nodes.remove(&id);
                gone.extend(g.nodes.iter().filter(|n| n.1.parent == id).map(|n| n.0.clone()));
            }
            say("204 No Content", "", "")
        }
        ("POST", p) => {
            let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
            let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
            let node = Node { name: s("name"), parent: v["parents"][0].as_str()?.into(), dir: p == "/api/files", data: vec![], time: s("modifiedTime") };
            g.n += 1;
            let id = format!("id{}", g.n);
            if node.dir {
                g.nodes.insert(id.clone(), node);
                return say("200 OK", "", &format!(r#"{{"id":"{id}"}}"#));
            }
            if g.no_room { return say("403 Forbidden", "", r#"{"error":{"errors":[{"reason":"storageQuotaExceeded"}],"message":"full"}}"#); }
            let total = h("x-upload-content-length")?.parse().ok()?;
            g.sessions.insert(format!("/s/{id}"), (node, total));
            say("200 OK", &format!("Location: {base}/s/{id}\r\n"), "")
        }
        ("PUT", p) => {
            if g.lose_session > 0 && h("content-range")?.contains("-") && !h("content-range")?.starts_with("bytes 0-") {
                g.lose_session -= 1;
                g.sessions.remove(p);
                return say("404 Not Found", "", "");
            }
            let s = g.sessions.get_mut(p)?;
            let r = h("content-range")?;
            let r = r.strip_prefix("bytes ")?;
            if let Some((a, z)) = r.split('/').next()?.split_once('-') {
                let (a, z): (usize, usize) = (a.parse().unwrap(), z.parse().unwrap());
                assert_eq!((a, z - a + 1), (s.0.data.len(), body.len()), "часть не с того места");
                assert!((z + 1) % (256 * 1024) == 0 || z + 1 == s.1 || a % (256 * 1024) != 0);
                s.0.data.extend(&body);
            }
            if s.0.data.len() < s.1 {
                let range = if s.0.data.is_empty() { String::new() } else { format!("Range: bytes=0-{}\r\n", s.0.data.len() - 1) };
                return say("308 Resume Incomplete", &range, "");
            }
            let id = p.rsplit('/').next()?.to_string();
            let node = g.sessions.remove(p)?.0;
            g.nodes.insert(id.clone(), node);
            let t = show(&g, &id);
            say("200 OK", "", &t)
        }
        _ => say("400 Bad Request", "", ""),
    }
}

fn start() -> (Arc<Mutex<Google>>, Urls) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let g: Arc<Mutex<Google>> = Default::default();
    let (g2, b2) = (g.clone(), base.clone());
    std::thread::spawn(move || l.incoming().flatten().for_each(|mut c| { serve(&mut c, &g2, &b2); }));
    let u = |p: &str| format!("{base}{p}");
    (g, Urls { auth: u("/auth"), token: u("/token"), revoke: u("/revoke"), api: u("/api"), upload: u("/upload") })
}
fn key() -> Key {
    Key::parse(r#"{"installed":{"client_id":"1-x.apps.googleusercontent.com","client_secret":"s"}}"#).unwrap()
}
fn bytes(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 7 + i / 251) as u8).collect()
}

#[test]
fn sign_in_goes_through_the_browser() {
    let (_g, u) = start();
    // «Браузер»: сначала чужой запрос без state, потом настоящий ответ.
    let browser = |code: &'static str| move |url: &str| {
        assert!(url.contains("code_challenge_method=S256") && url.contains("drive.file"));
        let part = |k: &str| url.split(&format!("{k}=")).nth(1).unwrap().split('&').next().unwrap().to_string();
        let (state, port) = (part("state"), part("redirect_uri").rsplit("%3A").next().unwrap().to_string());
        std::thread::spawn(move || {
            for q in ["/?code=evil&state=no".to_string(), format!("/?state={state}&{code}")] {
                let mut c = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
                write!(c, "GET {q} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
                let mut s = String::new();
                let _ = c.read_to_string(&mut s);
                assert_eq!(s.contains("Готово"), !q.contains("evil"));
            }
        });
    };
    assert_eq!(sign_in(&u, &key(), "Готово", browser("code=c%2F1"), || false), Ok("r".into()));
    assert_eq!(sign_in(&u, &key(), "Готово", browser("error=access_denied"), || false).unwrap_err().code, "google.denied");
    assert_eq!(sign_in(&u, &key(), "", |_| {}, || true).unwrap_err().code, "google.cancelled");
}

#[test]
fn upload_survives_trouble_and_proves_the_copy() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("Фото 'лето'");
    std::fs::create_dir_all(src.join("a/b")).unwrap();
    let big = bytes(9_000_001);
    std::fs::write(src.join("a/b/big.bin"), &big).unwrap();
    std::fs::write(src.join("пусто.txt"), "").unwrap();
    std::fs::write(src.join("a/x.txt"), "привет").unwrap();
    let (g, u) = start();
    let no = || false;
    let api = Drive::new(u.clone(), key(), "r".into(), &no);
    let a = api.about().unwrap();
    assert_eq!((a.account.as_str(), a.free), ("a@example.com", Some(70)));
    { let mut g = g.lock().unwrap(); (g.drop, g.busy, g.expire, g.lose_session, g.late_sums) = (2, 1, 1, 1, 2); }
    let mut seen: Vec<Progress> = vec![];
    let m = api.send(src.to_str().unwrap(), |p| seen.push(p.clone())).unwrap();
    assert_eq!((m.size, m.released), (9_000_013, true));
    assert!(seen.windows(2).all(|w| w[0].sent <= w[1].sent) && seen.iter().any(|p| p.offline));
    let end = seen.last().unwrap();
    assert_eq!((end.sent, end.files_done, end.offline), (9_000_013, 3, false));
    let at = |name: &str| g.lock().unwrap().nodes.iter().find(|n| n.1.name == name).map(|n| (n.0.clone(), n.1.clone())).unwrap();
    assert!(at("big.bin").1.data == big && at("big.bin").1.time.starts_with("20"));
    assert_eq!(at("big.bin").1.parent, at("b").0);
    assert_eq!(at("b").1.parent, at("a").0);
    assert_eq!(at("Фото 'лето'").1.parent, at("Cull Desktop").0);
    assert!(at("пусто.txt").1.data.is_empty());
    let count = || g.lock().unwrap().nodes.len();
    assert_eq!(count(), 7);
    assert_eq!(m.id, Some(at("Фото 'лето'").0));

    // Скачивание переживает обрывы и продолжает с того же места.
    g.lock().unwrap().cut = 2;
    let (back, id) = (d.path().join("back.bin"), at("big.bin").0);
    let last = std::cell::Cell::new(0);
    api.fetch(&id, &back, |n, all, _| { assert!(n >= last.get() && all == 9_000_001); last.set(n); }).unwrap();
    assert!(std::fs::read(&back).unwrap() == big && last.get() == 9_000_001);
    assert_eq!(api.fetch("чужой", &back, |_, _, _| {}).unwrap_err().code, "cloud.lost");

    // Испорченная копия: ошибка, всё созданное убрано, папка приложения одна.
    g.lock().unwrap().corrupt = true;
    assert_eq!(api.send(src.to_str().unwrap(), |_| {}).unwrap_err().code, "google.mismatch");
    assert_eq!(count(), 7);
    g.lock().unwrap().corrupt = false;
    g.lock().unwrap().no_room = true;
    assert_eq!(api.send(src.to_str().unwrap(), |_| {}).unwrap_err().code, "cloud.no_room");
    assert_eq!(count(), 7);
    g.lock().unwrap().no_room = false;
    // Отмена посреди файла.
    let stop = std::cell::Cell::new(false);
    let ask = || stop.get();
    let api = Drive::new(u.clone(), key(), "r".into(), &ask);
    assert_eq!(api.send(src.to_str().unwrap(), |p| stop.set(p.sent > 2_000_000)).unwrap_err().code, "cloud.cancelled");
    assert_eq!(count(), 7);
    // Файл изменили, пока он уходил.
    stop.set(false);
    let api = Drive::new(u.clone(), key(), "r".into(), &no);
    let touch = src.join("a/x.txt");
    assert_eq!(api.send(src.to_str().unwrap(), |p| if p.files_done == 3 { std::fs::write(&touch, "другое").unwrap() }).unwrap_err().code, "cloud.changed");
    assert_eq!(count(), 7);
    // Доступ отозвали.
    g.lock().unwrap().revoked = true;
    let api = Drive::new(u.clone(), key(), "r".into(), &no);
    assert_eq!(api.about().err().unwrap().code, "google.again");
    // Сервера нет.
    let mut api = Drive::new(Urls { token: "http://127.0.0.1:1/".into(), ..u }, key(), "r".into(), &no);
    api.patience = Duration::ZERO;
    assert_eq!(api.about().err().unwrap().code, "google.offline");
}
