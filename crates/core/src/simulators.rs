//! Симуляторы Xcode: устройства и скачанные для них версии систем. Всё делает сам simctl.
use crate::junk::{Item, Kind, Level, MIN};
use crate::msg::Msg;
use crate::run;
use serde_json::Value;
use std::path::Path;
use std::process::Command;

const DEVICE: &str = "simulator:device/";
const RUNTIME: &str = "simulator:runtime/";

/// simctl выбранного Xcode. Через xcrun не идём: без Xcode он предложил бы установить инструменты.
fn simctl() -> Option<String> {
    let chosen = std::fs::read_link("/var/db/xcode_select_link").ok().map(|p| p.to_string_lossy().into_owned());
    chosen.into_iter().chain(["/Applications/Xcode.app/Contents/Developer".to_string()])
        .map(|d| format!("{d}/usr/bin/simctl"))
        .find(|p| Path::new(p).exists())
}

fn ask(args: &[&str], secs: u64) -> Result<Vec<u8>, Msg> {
    let tool = simctl().ok_or("err.simctl")?;
    let dev = tool.trim_end_matches("/usr/bin/simctl").to_string();
    run::output(Command::new(&tool).env("DEVELOPER_DIR", dev).args(args), secs)
}
fn json(args: &[&str]) -> Result<Value, Msg> {
    serde_json::from_slice(&ask(args, 40)?).map_err(Msg::os)
}

fn item(path: String, title: String, size: u64, mtime: u32, level: Level, what: &'static str, why: &'static str) -> Item {
    let what = Msg::new(what).with("name", &title);
    Item { path, title, kind: Kind::Simulator, size, mtime, level, what, why: vec![why.into()], branch: None, picked: false, done: false, young: false, busy: None, ino: 0 }
}

/// «com.apple.CoreSimulator.SimRuntime.iOS-26-5» в «iOS 26.5».
fn system(id: &str) -> String {
    let s = id.rsplit('.').next().unwrap_or(id);
    s.split_once('-').map_or(s.into(), |(os, v)| format!("{os} {}", v.replace('-', ".")))
}

pub fn read(devices: &Value, runtimes: &Value, changed: impl Fn(&str) -> u32) -> Vec<Item> {
    let mut out = Vec::new();
    for (runtime, list) in devices["devices"].as_object().into_iter().flatten() {
        for d in list.as_array().into_iter().flatten() {
            let (Some(id), Some(name)) = (d["udid"].as_str(), d["name"].as_str()) else { continue };
            let size = d["dataPathSize"].as_u64().unwrap_or(0) + d["logPathSize"].as_u64().unwrap_or(0);
            if size < MIN {
                continue;
            }
            let lost = d["isAvailable"] == false;
            let used = match run::moment(d["lastBootedAt"].as_str().unwrap_or("")) {
                0 => changed(d["dataPath"].as_str().unwrap_or("")),
                t => t,
            };
            let title = format!("{name}, {}", system(runtime));
            let (level, what, why) = if lost { (Level::Safe, "what.sim_lost", "why.sim_lost") } else { (Level::Review, "what.sim_device", "why.sim_device") };
            let mut i = item(format!("{DEVICE}{id}"), title.clone(), size, used, level, what, why);
            i.busy = d["state"].as_str().filter(|s| *s != "Shutdown").map(|_| title);
            out.push(i);
        }
    }
    for (id, r) in runtimes.as_object().into_iter().flatten() {
        let size = r["sizeBytes"].as_u64().unwrap_or(0);
        if size < MIN || r["deletable"] != true {
            continue;
        }
        let title = system(r["runtimeIdentifier"].as_str().unwrap_or("?"));
        let used = run::moment(r["lastUsedAt"].as_str().unwrap_or(""));
        out.push(item(format!("{RUNTIME}{id}"), title, size, used, Level::Review, "what.sim_runtime", "why.sim_runtime"));
    }
    out
}

pub fn find() -> Vec<Item> {
    if simctl().is_none() {
        return vec![];
    }
    let devices = json(&["list", "devices", "-j"]).unwrap_or_default();
    let runtimes = json(&["runtime", "list", "-j"]).unwrap_or_default();
    read(&devices, &runtimes, |p| {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(p).map_or(0, |m| m.mtime().max(0) as u32)
    })
}

/// Удаляет одно устройство или одну систему. Запущенное устройство не трогает.
pub fn remove(path: &str) -> Result<(), Msg> {
    // Идентификатор уходит в чужую программу, поэтому ничего, кроме него, туда попасть не должно.
    let plain = |id: &str| id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    if let Some(id) = path.strip_prefix(RUNTIME).filter(|i| plain(i)) {
        return ask(&["runtime", "delete", id], 300).map(|_| ());
    }
    let id = path.strip_prefix(DEVICE).filter(|i| plain(i)).ok_or("err.path")?;
    let all = json(&["list", "devices", "-j"])?;
    let d = all["devices"].as_object().into_iter().flatten().flat_map(|x| x.1.as_array().into_iter().flatten())
        .find(|d| d["udid"] == id).ok_or("err.gone")?;
    if d["state"] != "Shutdown" {
        return Err(Msg::new("err.running").with("name", d["name"].as_str().unwrap_or("")));
    }
    ask(&["delete", id], 120).map(|_| ())
}
