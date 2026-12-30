//! Docker: кеш сборки и образы, которые никому не нужны. Тома только показываем: в них живут базы данных.
//! Говорим прямо с движком на этом Mac через его сокет, поэтому до чужого сервера из настроек docker не доберёмся.
use crate::junk::{Item, Kind, Level, MIN};
use crate::msg::Msg;
use crate::run;
use serde_json::Value;
use std::process::Command;

pub const CACHE: &str = "docker:cache";
const IMAGE: &str = "docker:image/";
const VOLUME: &str = "docker:volume/";

/// Сокеты OrbStack, Docker Desktop, Colima и Rancher Desktop.
pub fn socket(home: &str) -> Option<String> {
    let at = |r: &str| format!("{home}/{r}");
    [at(".orbstack/run/docker.sock"), at(".docker/run/docker.sock"), at(".colima/default/docker.sock"), at(".rd/docker.sock"), "/var/run/docker.sock".into()]
        .into_iter()
        .find(|s| std::os::unix::net::UnixStream::connect(s).is_ok())
}

/// Есть ли Docker на этом Mac, даже если сейчас он не запущен.
pub fn installed(home: &str) -> bool {
    ["/Applications/OrbStack.app", "/Applications/Docker.app", "/Applications/Rancher Desktop.app"].iter().any(|p| std::path::Path::new(p).exists())
        || std::path::Path::new(&format!("{home}/.colima")).exists()
}

fn ask(sock: &str, method: &str, path: &str, secs: u64) -> Result<Value, Msg> {
    // Старая версия протокола понятна и новым движкам, а в новой размеры отдаются иначе.
    for v in ["v1.44", "v1.41"] {
        let mut c = Command::new("/usr/bin/curl");
        c.args(["-sS", "-q", "--unix-socket", sock, "-X", method, "-w", "\n%{http_code}", &format!("http://docker/{v}{path}")]);
        let out = String::from_utf8_lossy(&run::output(&mut c, secs)?).into_owned();
        let (body, code) = out.rsplit_once('\n').ok_or("err.docker")?;
        let json: Value = serde_json::from_str(body).unwrap_or(Value::Null);
        let text = json["message"].as_str().unwrap_or("");
        match code.parse::<u16>().unwrap_or(0) {
            200..=299 => return Ok(json),
            400 if text.contains("API version") || text.contains("client version") => continue,
            _ => return Err(if text.is_empty() { "err.docker".into() } else { Msg::os(text) }),
        }
    }
    Err("err.docker".into())
}

fn usage(sock: &str) -> Result<Value, Msg> {
    ask(sock, "GET", "/system/df", 40)
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], |a| a)
}

/// Имена образа без служебного «<none>:<none>».
fn tags(i: &Value) -> Vec<&str> {
    list(&i["RepoTags"]).iter().filter_map(|t| t.as_str()).filter(|t| !t.contains("<none>")).collect()
}

fn item(path: String, title: String, size: u64, mtime: u32, level: Level, what: Msg, why: &'static str) -> Item {
    Item { path, title, kind: Kind::Docker, size, mtime, level, what, why: vec![why.into()], branch: None, picked: false, done: false, young: false, busy: None, ino: 0 }
}

/// Разбирает ответ движка. `tagged` узнаёт, когда образ появился на этом Mac: дата в нём самом это дата сборки у автора.
pub fn read(df: &Value, tagged: impl Fn(&str) -> u32) -> Vec<Item> {
    let mut out = Vec::new();
    // Слои, которые сейчас в работе, и те, что общие с образами, движок не отдаст.
    let free: Vec<&Value> = list(&df["BuildCache"]).iter().filter(|c| c["InUse"] != true && c["Shared"] != true).collect();
    let bytes: u64 = free.iter().filter_map(|c| c["Size"].as_u64()).sum();
    if bytes >= MIN {
        let used = |c: &&Value| run::moment(c["LastUsedAt"].as_str().or(c["CreatedAt"].as_str()).unwrap_or(""));
        let last = free.iter().map(used).max().unwrap_or(0);
        out.push(item(CACHE.into(), "Build cache".into(), bytes, last, Level::Safe, "what.docker_cache".into(), "why.docker_cache"));
    }
    for i in list(&df["Images"]) {
        let (Some(id), Some(size)) = (i["Id"].as_str(), i["Size"].as_u64()) else { continue };
        // Остановленный контейнер тоже держит образ. Отрицательное число значит «не посчитано».
        if i["Containers"].as_i64() != Some(0) {
            continue;
        }
        let own = size.saturating_sub(i["SharedSize"].as_i64().unwrap_or(0).max(0) as u64);
        if own < MIN {
            continue;
        }
        let names = tags(i);
        let made = i["Created"].as_u64().unwrap_or(0).min(u32::MAX as u64) as u32;
        let path = format!("{IMAGE}{id}");
        let short = id.trim_start_matches("sha256:").get(..12).unwrap_or(id);
        out.push(match names.first() {
            Some(n) => item(path, n.to_string(), own, made.max(tagged(id)), Level::Review, "what.docker_image".into(), "why.docker_image"),
            None => item(path, short.into(), own, made, Level::Safe, "what.docker_dangling".into(), "why.docker_dangling"),
        });
    }
    for v in list(&df["Volumes"]) {
        let (Some(name), Some(size)) = (v["Name"].as_str(), v["UsageData"]["Size"].as_u64()) else { continue };
        if size >= MIN {
            let made = run::moment(v["CreatedAt"].as_str().unwrap_or(""));
            out.push(item(format!("{VOLUME}{name}"), name.into(), size, made, Level::Blocked, "what.docker_volume".into(), "why.docker_volume"));
        }
    }
    out
}

pub fn find(home: &str) -> Vec<Item> {
    let Some(s) = socket(home) else { return vec![] };
    let Ok(df) = usage(&s) else { return vec![] };
    read(&df, |id| {
        ask(&s, "GET", &format!("/images/{id}/json"), 10).map_or(0, |v| run::moment(v["Metadata"]["LastTagTime"].as_str().unwrap_or("")))
    })
}

/// Удаляет одну находку. Перед этим спрашивает движок заново: образ мог понадобиться контейнеру.
pub fn remove(path: &str, home: &str) -> Result<(), Msg> {
    let s = socket(home).ok_or("err.docker")?;
    if path == CACHE {
        return ask(&s, "POST", "/build/prune?all=true", 600).map(|_| ());
    }
    let id = path.strip_prefix(IMAGE).ok_or("err.protected")?;
    let df = usage(&s)?;
    let i = list(&df["Images"]).iter().find(|i| i["Id"] == id).ok_or("err.gone")?;
    if i["Containers"].as_i64() != Some(0) {
        return Err("err.docker_used".into());
    }
    // Образ с несколькими именами движок удаляет только по одному имени. Силой не просим никогда.
    let names = tags(i);
    for n in if names.is_empty() { vec![id] } else { names } {
        ask(&s, "DELETE", &format!("/images/{n}"), 120)?;
    }
    Ok(())
}
