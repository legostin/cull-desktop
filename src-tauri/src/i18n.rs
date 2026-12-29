//! Переводы для меню и уведомлений. Те же файлы читает окно.
use std::collections::HashMap;
use safer_core::NAME;
use std::sync::{OnceLock, RwLock};

macro_rules! langs {
    ($($code:literal),*) => {
        const FILES: &[(&str, &str)] = &[$(($code, include_str!(concat!("../../locales/", $code, ".json")))),*];
    };
}
langs!("en", "ru", "es", "zh", "fr", "de", "pt", "ja", "ko", "it", "tr", "hi", "ar");

type Dict = HashMap<String, String>;
static ALL: OnceLock<HashMap<&'static str, Dict>> = OnceLock::new();
static NOW: RwLock<&'static str> = RwLock::new("en");

fn all() -> &'static HashMap<&'static str, Dict> {
    ALL.get_or_init(|| {
        FILES.iter().map(|(c, f)| (*c, serde_json::from_str(f).expect("файл перевода"))).collect()
    })
}

/// Первый поддерживаемый язык из списка языков системы.
pub fn system() -> &'static str {
    let list = objc2_foundation::NSLocale::preferredLanguages();
    for l in list.iter() {
        let l = l.to_string().to_lowercase();
        if let Some((c, _)) = FILES.iter().find(|(c, _)| l.split(['-', '_']).next() == Some(*c)) {
            return c;
        }
    }
    "en"
}

/// "auto" или код языка.
pub fn choose(lang: &str) {
    let l = FILES.iter().map(|f| f.0).find(|c| *c == lang).unwrap_or_else(system);
    *NOW.write().unwrap() = l;
}
pub fn current() -> &'static str {
    *NOW.read().unwrap()
}

pub fn t(key: &str, args: &[(&str, &str)]) -> String {
    let mut s = all()[current()]
        .get(key)
        .or_else(|| all()["en"].get(key))
        .cloned()
        .unwrap_or_else(|| key.to_string());
    s = s.replace("{app}", NAME);
    for (k, v) in args {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

/// Размер в десятичных единицах, как в Finder.
pub fn size(bytes: u64) -> String {
    let (v, u) = match bytes {
        b if b >= 1_000_000_000_000 => (b as f64 / 1e12, "unit.tb"),
        b if b >= 1_000_000_000 => (b as f64 / 1e9, "unit.gb"),
        b if b >= 1_000_000 => (b as f64 / 1e6, "unit.mb"),
        b => (b as f64 / 1e3, "unit.kb"),
    };
    let digits = if v < 10.0 && u != "unit.kb" && u != "unit.mb" { 1 } else { 0 };
    let mut n = format!("{v:.digits$}");
    if n.ends_with(".0") {
        n.truncate(n.len() - 2);
    }
    format!("{}\u{a0}{}", n.replace('.', &t("num.decimal", &[])), t(u, &[]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    fn holes(s: &str) -> BTreeSet<String> {
        s.split('{').skip(1).filter_map(|p| p.split_once('}').map(|x| x.0.to_string())).filter(|h| h != "app").collect()
    }
    #[test]
    fn one_name_everywhere() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["productName"], NAME);
    }
    #[test]
    fn locales_are_complete() {
        let en = &all()["en"];
        for (code, d) in all() {
            let a: BTreeSet<_> = en.keys().collect();
            let b: BTreeSet<_> = d.keys().collect();
            assert_eq!(a, b, "ключи {code}");
            for (k, v) in d {
                assert!(!v.trim().is_empty(), "{code} {k}");
                assert_eq!(holes(v), holes(&en[k]), "подстановки {code} {k}");
            }
        }
    }
}
