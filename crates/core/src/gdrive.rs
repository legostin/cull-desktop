//! Google Диск напрямую через его API, без программы Google.
//! Право `drive.file` открывает только файлы, которые создало само приложение.
use crate::cloud::{FOLDER, Moved, Progress, walk};
use crate::hash::{self, hex};
use crate::msg::Msg;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
const DIR: &str = "application/vnd.google-apps.folder";
/// Размер части обязан быть кратен 256 КБ.
const UNIT: u64 = 256 * 1024;

/// Ключ приложения из Google Cloud. У настольных программ он не считается тайной,
/// защищает вход PKCE, а доступ даёт только `refresh` конкретного человека.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Key {
    pub id: String,
    pub secret: String,
}
impl Key {
    /// Файл, который скачивается из Google Cloud для клиента типа Desktop app.
    pub fn parse(text: &str) -> Result<Key, Msg> {
        let v: Value = serde_json::from_str(text).map_err(|_| "google.bad_key")?;
        let get = |k: &str| v["installed"][k].as_str().unwrap_or("").to_string();
        let k = Key { id: get("client_id"), secret: get("client_secret") };
        if k.id.ends_with(".apps.googleusercontent.com") { Ok(k) } else { Err("google.bad_key".into()) }
    }
}

/// Адреса Google. В тестах их подменяет сервер на этом же компьютере.
#[derive(Clone)]
pub struct Urls {
    pub auth: String,
    pub token: String,
    pub revoke: String,
    pub api: String,
    pub upload: String,
}
impl Default for Urls {
    fn default() -> Urls {
        Urls {
            auth: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
            revoke: "https://oauth2.googleapis.com/revoke".into(),
            api: "https://www.googleapis.com/drive/v3".into(),
            upload: "https://www.googleapis.com/upload/drive/v3/files".into(),
        }
    }
}

struct Reply {
    status: u16,
    location: Option<String>,
    range: Option<String>,
    body: String,
}
impl Reply {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_default()
    }
    fn reason(&self) -> String {
        let v = self.json();
        let r = v["error"]["errors"][0]["reason"].as_str().or(v["error"].as_str());
        r.unwrap_or_default().to_string()
    }
    fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
    /// Временная беда: стоит подождать и повторить.
    fn passing(&self) -> bool {
        self.status >= 500 || self.status == 429 || (self.status == 403 && self.reason().contains("ateLimitExceeded"))
    }
    fn error(&self) -> Msg {
        match (self.status, self.reason().as_str()) {
            (_, "storageQuotaExceeded") => "cloud.no_room".into(),
            (401, _) => "google.again".into(),
            _ => {
                let v = self.json();
                let text = v["error"]["message"].as_str().or(v["error_description"].as_str()).unwrap_or_default();
                Msg::os(format!("Google {}: {text}", self.status))
            }
        }
    }
}

fn agent() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    // Сертификаты проверяет сама macOS.
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        // Ответ 308 у загрузки значит «продолжай», а не переезд.
        .max_redirects(0)
        .max_redirects_will_error(false)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .into()
}

fn read(r: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Reply, String> {
    let mut r = r.map_err(|e| e.to_string())?;
    let head = |k: &str| r.headers().get(k).and_then(|v| v.to_str().ok()).map(String::from);
    let (location, range) = (head("location"), head("range"));
    let body = r.body_mut().read_to_string().map_err(|e| e.to_string())?;
    Ok(Reply { status: r.status().as_u16(), location, range, body })
}

pub fn encode(s: &str) -> String {
    s.bytes().fold(String::new(), |mut o, b| {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { o.push(b as char) } else { o += &format!("%{b:02X}") }
        o
    })
}
fn decode(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(if b[i] == b'+' { b' ' } else { b[i] }));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}
fn form(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(k, v)| format!("{k}={}", encode(v))).collect::<Vec<_>>().join("&")
}

/// 43 случайных знака.
fn random() -> Result<String, Msg> {
    let mut b = [0u8; 32];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(Msg::os)?;
    Ok(base64url(&b))
}
fn base64url(b: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut o = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            o.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    o
}

/// Вход через браузер человека. Пароль видит только Google. Возвращает ключ обновления.
/// `open` открывает страницу, `page` — что показать в браузере после входа.
pub fn sign_in(urls: &Urls, key: &Key, page: &str, open: impl FnOnce(&str), cancelled: impl Fn() -> bool) -> Result<String, Msg> {
    let door = TcpListener::bind("127.0.0.1:0").map_err(Msg::os)?;
    door.set_nonblocking(true).map_err(Msg::os)?;
    let back = format!("http://127.0.0.1:{}", door.local_addr().map_err(Msg::os)?.port());
    let (state, verifier) = (random()?, random()?);
    let mut s = hash::Sums::new();
    s.add(verifier.as_bytes());
    let challenge = base64url(&s.end().0);
    open(&format!(
        "{}?{}",
        urls.auth,
        form(&[
            ("client_id", &key.id),
            ("redirect_uri", &back),
            ("response_type", "code"),
            ("scope", SCOPE),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("state", &state),
        ])
    ));
    let began = Instant::now();
    let code = loop {
        if cancelled() {
            return Err("google.cancelled".into());
        }
        if began.elapsed() > Duration::from_secs(300) {
            return Err("google.timeout".into());
        }
        let Ok((mut c, _)) = door.accept() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let _ = c.set_nonblocking(false);
        let _ = c.set_read_timeout(Some(Duration::from_secs(3)));
        let mut head = Vec::new();
        let mut b = [0u8; 2048];
        while !head.windows(4).any(|w| w == b"\r\n\r\n") && head.len() < 16_384 {
            match c.read(&mut b) {
                Ok(n) if n > 0 => head.extend(&b[..n]),
                _ => break,
            }
        }
        let head = String::from_utf8_lossy(&head).into_owned();
        let query = head.split(' ').nth(1).and_then(|p| p.split_once('?')).map_or("", |q| q.1);
        let got: HashMap<&str, String> = query.split('&').filter_map(|p| p.split_once('=')).map(|(k, v)| (k, decode(v))).collect();
        // Чужой запрос на этот порт без нашего state ничего не решает.
        if got.get("state") != Some(&state) {
            let _ = c.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            continue;
        }
        let html = format!("<!doctype html><meta charset=utf-8><title>{}</title><body style='font:18px system-ui;display:grid;place-items:center;height:90vh'>{page}", crate::NAME);
        let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}", html.len());
        match got.get("code") {
            Some(code) => break code.clone(),
            None => return Err("google.denied".into()),
        }
    };
    let r = post_form(&agent(), &urls.token, &[
        ("client_id", &key.id),
        ("client_secret", &key.secret),
        ("code", &code),
        ("code_verifier", &verifier),
        ("grant_type", "authorization_code"),
        ("redirect_uri", &back),
    ])
    .map_err(|_| Msg::new("google.offline"))?;
    let v = r.json();
    match v["refresh_token"].as_str() {
        Some(t) if r.ok() && v["scope"].as_str().is_some_and(|s| s.split(' ').any(|s| s == SCOPE)) => Ok(t.into()),
        _ if r.ok() => Err("google.denied".into()),
        _ => Err(r.error()),
    }
}

fn post_form(a: &ureq::Agent, url: &str, pairs: &[(&str, &str)]) -> Result<Reply, String> {
    read(a.post(url).header("Content-Type", "application/x-www-form-urlencoded").send(form(pairs).as_bytes()))
}

/// Отзывает доступ на стороне Google.
pub fn sign_out(urls: &Urls, refresh: &str) -> bool {
    post_form(&agent(), &urls.revoke, &[("token", refresh)]).is_ok_and(|r| r.ok())
}

pub struct About {
    pub account: String,
    pub free: Option<u64>,
}

pub struct Drive<'a> {
    pub urls: Urls,
    agent: ureq::Agent,
    key: Key,
    refresh: String,
    access: RefCell<Option<(String, Instant)>>,
    cancelled: &'a dyn Fn() -> bool,
    /// Сколько ждать связь, прежде чем сдаться.
    pub patience: Duration,
}

impl<'a> Drive<'a> {
    pub fn new(urls: Urls, key: Key, refresh: String, cancelled: &'a dyn Fn() -> bool) -> Drive<'a> {
        Drive { urls, agent: agent(), key, refresh, access: RefCell::new(None), cancelled, patience: Duration::from_secs(600) }
    }

    fn token(&self) -> Result<Result<String, Msg>, String> {
        if let Some((t, until)) = &*self.access.borrow()
            && Instant::now() < *until
        {
            return Ok(Ok(t.clone()));
        }
        let r = post_form(&self.agent, &self.urls.token, &[
            ("client_id", &self.key.id),
            ("client_secret", &self.key.secret),
            ("grant_type", "refresh_token"),
            ("refresh_token", &self.refresh),
        ])?;
        if r.passing() {
            return Err(format!("Google {}", r.status));
        }
        let v = r.json();
        let Some(t) = v["access_token"].as_str().filter(|_| r.ok()) else {
            return Ok(Err(if r.reason() == "invalid_grant" { "google.again".into() } else { r.error() }));
        };
        let life = v["expires_in"].as_u64().unwrap_or(3600).saturating_sub(120);
        *self.access.borrow_mut() = Some((t.into(), Instant::now() + Duration::from_secs(life)));
        Ok(Ok(t.into()))
    }

    /// Повторяет запрос, пока связь не вернётся. `wait` узнаёт о каждой неудаче.
    fn call(&self, mut wait: impl FnMut(), f: impl Fn(&str) -> Result<Reply, String>) -> Result<Reply, Msg> {
        let began = Instant::now();
        let (mut pause, mut renewed) = (1, false);
        loop {
            if (self.cancelled)() {
                return Err("cloud.cancelled".into());
            }
            let r = match self.token() {
                Ok(Err(e)) => return Err(e),
                Ok(Ok(t)) => f(&t),
                Err(e) => Err(e),
            };
            match r {
                // Ключ доступа мог истечь раньше обещанного: берём новый один раз.
                Ok(r) if r.status == 401 && !renewed => {
                    renewed = true;
                    *self.access.borrow_mut() = None;
                    continue;
                }
                Ok(r) if !r.passing() => return Ok(r),
                _ => {}
            }
            if began.elapsed() > self.patience {
                return Err("google.offline".into());
            }
            wait();
            for _ in 0..pause * 5 {
                if (self.cancelled)() {
                    return Err("cloud.cancelled".into());
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            pause = (pause * 2).min(30);
        }
    }

    fn get(&self, tail: &str) -> Result<Value, Msg> {
        let url = format!("{}/{tail}", self.urls.api);
        let r = self.call(|| {}, |t| read(self.agent.get(&url).header("Authorization", format!("Bearer {t}")).call()))?;
        if r.ok() { Ok(r.json()) } else { Err(r.error()) }
    }

    pub fn about(&self) -> Result<About, Msg> {
        let v = self.get("about?fields=user(emailAddress),storageQuota(limit,usage)")?;
        let n = |k: &str| v["storageQuota"][k].as_str().and_then(|s| s.parse::<u64>().ok());
        Ok(About {
            account: v["user"]["emailAddress"].as_str().unwrap_or_default().into(),
            free: n("limit").map(|l| l.saturating_sub(n("usage").unwrap_or(0))),
        })
    }

    fn make_dir(&self, name: &str, parent: &str) -> Result<String, Msg> {
        let url = format!("{}/files?fields=id", self.urls.api);
        let body = json!({ "name": name, "mimeType": DIR, "parents": [parent] }).to_string();
        let r = self.call(|| {}, |t| {
            read(self.agent.post(&url).header("Authorization", format!("Bearer {t}")).header("Content-Type", "application/json; charset=UTF-8").send(body.as_bytes()))
        })?;
        r.json()["id"].as_str().filter(|_| r.ok()).map(String::from).ok_or_else(|| r.error())
    }

    /// Папка приложения. Чужую папку с тем же именем это право не видит, поэтому возьмём только свою.
    fn home(&self) -> Result<String, Msg> {
        let q = format!("name = '{FOLDER}' and mimeType = '{DIR}' and trashed = false and 'root' in parents");
        let v = self.get(&format!("files?fields=files(id)&q={}", encode(&q)))?;
        match v["files"][0]["id"].as_str() {
            Some(id) => Ok(id.into()),
            None => self.make_dir(FOLDER, "root"),
        }
    }

    /// Убирает то, что сами только что создали.
    fn erase(&self, id: &str) {
        let url = format!("{}/files/{id}", self.urls.api);
        // Отмена уже нажата, поэтому идём мимо `call`, который её слушает.
        for _ in 0..3 {
            if let Ok(Ok(t)) = self.token()
                && read(self.agent.delete(&url).header("Authorization", format!("Bearer {t}")).call()).is_ok_and(|r| r.ok() || r.status == 404)
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    /// Отправляет один файл по частям и сверяет контрольную сумму. `step` получает отправленные байты и есть ли связь.
    fn put(&self, from: &Path, name: &str, parent: &str, len: u64, mtime: i64, mut step: impl FnMut(u64, bool)) -> Result<String, Msg> {
        let file = std::fs::File::open(from).map_err(Msg::os)?;
        let start = format!("{}?uploadType=resumable&fields=id,size,sha256Checksum,md5Checksum", self.urls.upload);
        let about = json!({ "name": name, "parents": [parent], "modifiedTime": rfc3339(mtime) }).to_string();
        let mut again = 0;
        'session: loop {
            let r = self.call(|| step(0, false), |t| {
                read(self.agent.post(&start)
                    .header("Authorization", format!("Bearer {t}"))
                    .header("Content-Type", "application/json; charset=UTF-8")
                    .header("X-Upload-Content-Length", len.to_string())
                    .send(about.as_bytes()))
            })?;
            let Some(session) = r.location.clone().filter(|_| r.ok()) else { return Err(r.error()) };
            let mut sums = Some(hash::Sums::new());
            let (mut at, mut summed, mut size) = (0u64, 0u64, 4 * UNIT);
            // После обрыва не знаем, что дошло: сначала спрашиваем.
            let mut ask = false;
            let mut idle = 0;
            let last = loop {
                let n = if ask { 0 } else { size.min(len - at) };
                let mut buf = vec![0u8; n as usize];
                file.read_exact_at(&mut buf, at).map_err(|_| "cloud.changed")?;
                if at + n > summed && !ask {
                    if let Some(s) = &mut sums {
                        s.add(&buf[(summed - at) as usize..]);
                    }
                    summed = at + n;
                }
                let range = match (ask || len == 0, n) {
                    (true, _) => format!("bytes */{len}"),
                    _ => format!("bytes {at}-{}/{len}", at + n - 1),
                };
                let sent = Instant::now();
                // Одна попытка на запрос: после неудачи сервер мог принять часть, повторять вслепую нельзя.
                let lost = std::cell::Cell::new(false);
                let r = self.call(|| step(at, false), |t| {
                    let range = if lost.get() { format!("bytes */{len}") } else { range.clone() };
                    let body: &[u8] = if lost.get() { &[] } else { &buf };
                    let r = read(self.agent.put(&session).header("Authorization", format!("Bearer {t}")).header("Content-Range", range).send(body));
                    lost.set(true);
                    r
                })?;
                match r.status {
                    200 | 201 => break r.json(),
                    308 => {
                        ask = false;
                        let next = r.range.as_deref().and_then(|s| s.rsplit('-').next()?.parse::<u64>().ok()).map_or(0, |x| x + 1);
                        if next > len {
                            return Err(r.error());
                        }
                        at = next;
                        step(at, true);
                        // Подбираем размер так, чтобы часть уходила за секунду-две: полоса идёт ровно, отмена быстрая.
                        let t = sent.elapsed();
                        if t < Duration::from_millis(700) && size < 64 * UNIT {
                            size *= 2;
                        } else if t > Duration::from_secs(4) && size > UNIT {
                            size /= 2;
                        }
                        // Всё ушло, но Google ещё не ответил, что файл готов.
                        if at == len {
                            ask = true;
                            idle += 1;
                            if idle > 60 {
                                return Err("google.offline".into());
                            }
                            std::thread::sleep(Duration::from_millis(500));
                        }
                    }
                    // Сессия устарела: начинаем этот файл заново.
                    404 | 410 if again < 3 => {
                        again += 1;
                        continue 'session;
                    }
                    _ => return Err(r.error()),
                }
            };
            let id = last["id"].as_str().ok_or("google.mismatch")?.to_string();
            let (sha, md5) = sums.take().map(|s| s.end()).unwrap_or_default();
            let mut v = last;
            for turn in 0.. {
                let same = |k: &str, b: &[u8]| v[k].as_str().map(|s| s.eq_ignore_ascii_case(&hex(b)));
                match same("sha256Checksum", &sha).or(same("md5Checksum", &md5)) {
                    Some(true) if summed == len => {
                        step(len, true);
                        return Ok(id);
                    }
                    None if turn < 5 => {
                        std::thread::sleep(Duration::from_millis(500 * turn));
                        match self.get(&format!("files/{id}?fields=id,sha256Checksum,md5Checksum")) {
                            Ok(x) => v = x,
                            Err(e) => {
                                self.erase(&id);
                                return Err(e);
                            }
                        }
                    }
                    _ => {
                        self.erase(&id);
                        return Err("google.mismatch".into());
                    }
                }
            }
        }
    }

    /// Скачивает свой файл. После обрыва продолжает с того же места.
    pub fn fetch(&self, id: &str, to: &Path, mut step: impl FnMut(u64, u64, bool)) -> Result<(), Msg> {
        let about = self.call(|| {}, |t| {
            read(self.agent.get(format!("{}/files/{id}?fields=id,size,trashed", self.urls.api)).header("Authorization", format!("Bearer {t}")).call())
        })?;
        if about.status == 404 {
            return Err("cloud.lost".into());
        }
        if !about.ok() {
            return Err(about.error());
        }
        let total = about.json()["size"].as_str().and_then(|s| s.parse::<u64>().ok()).ok_or("cloud.lost")?;
        let url = format!("{}/files/{id}?alt=media", self.urls.api);
        let mut out = std::fs::File::create(to).map_err(Msg::os)?;
        let at = std::cell::Cell::new(0u64);
        while at.get() < total {
            let before = at.get();
            let step = RefCell::new(&mut step);
            let out = RefCell::new(&mut out);
            let full = std::cell::Cell::new(None);
            let r = self.call(|| (step.borrow_mut())(at.get(), total, false), |t| {
                let from = at.get();
                let r = self.agent.get(&url).header("Authorization", format!("Bearer {t}")).header("Range", format!("bytes={from}-")).call();
                let mut r = r.map_err(|e| e.to_string())?;
                let status = r.status().as_u16();
                if status != 206 && !(status == 200 && from == 0) {
                    return read(Ok(r));
                }
                let mut body = r.body_mut().as_reader();
                let mut buf = vec![0u8; 1 << 18];
                while !(self.cancelled)() {
                    match body.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if let Err(e) = out.borrow_mut().write_all(&buf[..n]) {
                                full.set(Some(Msg::os(e)));
                                break;
                            }
                            at.set(at.get() + n as u64);
                            (step.borrow_mut())(at.get().min(total), total, true);
                        }
                        Err(_) => break,
                    }
                }
                Ok(Reply { status: 200, location: None, range: None, body: String::new() })
            })?;
            if let Some(e) = full.take() {
                return Err(e);
            }
            if !r.ok() {
                return Err(r.error());
            }
            if (self.cancelled)() {
                return Err("cloud.cancelled".into());
            }
            if at.get() == before {
                std::thread::sleep(Duration::from_secs(1).min(self.patience));
                if self.patience.is_zero() {
                    return Err("google.offline".into());
                }
            }
        }
        if at.get() == total { Ok(()) } else { Err("google.mismatch".into()) }
    }

    /// Выгружает файл или папку. Успех означает, что суммы всех файлов сошлись и оригинал за это время не менялся.
    pub fn send(&self, src: &str, mut step: impl FnMut(&Progress)) -> Result<Moved, Msg> {
        let src = Path::new(src);
        let name = src.file_name().ok_or("err.path")?.to_string_lossy().into_owned();
        let seen = walk(src)?;
        let (dirs, files) = (&seen.dirs, &seen.files);
        if files.is_empty() {
            return Err("cloud.empty".into());
        }
        let total: u64 = files.iter().map(|f| f.len).sum();
        let mut p = Progress { stage: "send", total, files: files.len(), ..Default::default() };
        step(&p);
        let home = self.home()?;
        // Первое, что создали в папке приложения: сам файл или папка со всем внутри.
        let mut top = None;
        let result = (|| {
            let mut ids: HashMap<PathBuf, String> = HashMap::new();
            for d in dirs {
                let (parent, name) = match d.parent() {
                    Some(up) => (ids[up].clone(), d.file_name().unwrap_or_default().to_string_lossy().into_owned()),
                    None => (home.clone(), name.clone()),
                };
                let id = self.make_dir(&name, &parent)?;
                top.get_or_insert(id.clone());
                ids.insert(d.clone(), id);
            }
            let mut before = 0;
            for f in files {
                let single = f.rel.as_os_str().is_empty();
                let from = if single { src.to_path_buf() } else { src.join(&f.rel) };
                let parent = f.rel.parent().and_then(|d| ids.get(d)).unwrap_or(&home);
                let name = from.file_name().unwrap_or_default().to_string_lossy();
                let id = self.put(&from, &name, parent, f.len, f.mtime.0, |sent, online| {
                    p.sent = (before + sent).max(p.sent);
                    p.offline = !online;
                    step(&p);
                })?;
                top.get_or_insert(id);
                before += f.len;
                p.files_done += 1;
                p.sent = before;
                step(&p);
            }
            if walk(src)? == seen { Ok(()) } else { Err(Msg::new("cloud.changed")) }
        })();
        if let Err(e) = result {
            if let Some(id) = top {
                self.erase(&id);
            }
            return Err(e);
        }
        Ok(Moved { to: format!("{FOLDER}/{name}"), size: total, released: true, id: top })
    }
}

/// Время файла в виде, который понимает Google.
fn rfc3339(ts: i64) -> String {
    let (days, s) = (ts.div_euclid(86_400), ts.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + (m <= 2) as i64;
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", s / 3600, s / 60 % 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_parts_are_right() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(1_709_210_096), "2024-02-29T12:34:56Z");
        assert_eq!(decode(&encode("Ёж & a=b+c%")), "Ёж & a=b+c%");
        let mut s = hash::Sums::new();
        s.add(b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk");
        // Пример из RFC 7636.
        assert_eq!(base64url(&s.end().0), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert_eq!(hex(&hash::Sums::new().end().1), "d41d8cd98f00b204e9800998ecf8427e");
        assert!(Key::parse(r#"{"web":{"client_id":"a.apps.googleusercontent.com"}}"#).is_err());
    }
}
