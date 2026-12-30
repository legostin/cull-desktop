//! Ядро Cull Desktop: сканер, дерево диска, поиск мусора, очистка, история.
/// Имя, которое видит человек. То же стоит в tauri.conf.json, совпадение проверяет тест.
pub const NAME: &str = "Cull Desktop";

pub mod age;
pub mod agents;
pub mod apps;
pub mod auto;
pub mod capture;
pub mod clean;
pub mod cloud;
pub mod copies;
pub mod docker;
pub mod dupes;
pub mod engine;
pub mod gdrive;
pub mod git;
pub mod grow;
pub mod guard;
pub mod hash;
pub mod history;
pub mod junk;
pub mod kind;
pub mod layout;
pub mod msg;
pub mod pack;
pub mod ollama;
pub mod run;
pub mod scan;
pub mod search;
pub mod simulators;
pub mod slice;
pub mod sys;
pub mod tree;
pub mod watch;

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
