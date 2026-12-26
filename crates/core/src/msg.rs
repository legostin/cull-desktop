//! Сообщение для человека без текста: код и значения. Переводит его интерфейс.
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Msg {
    pub code: &'static str,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub args: BTreeMap<&'static str, String>,
}

impl Msg {
    pub fn new(code: &'static str) -> Msg {
        Msg { code, args: BTreeMap::new() }
    }
    pub fn with(mut self, key: &'static str, value: impl ToString) -> Msg {
        self.args.insert(key, value.to_string());
        self
    }
    /// Ошибка системы: её текст приходит уже готовым.
    pub fn os(text: impl ToString) -> Msg {
        Msg::new("err.os").with("text", text)
    }
}

impl From<&'static str> for Msg {
    fn from(code: &'static str) -> Msg {
        Msg::new(code)
    }
}
