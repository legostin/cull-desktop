//! Давность: какие находки уже достаточно старые, чтобы о них говорить.
use crate::junk::{Item, Kind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Сколько дней вещь должна пролежать без изменений. 0: любая.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Age {
    pub all: u32,
    /// Свой срок для отдельных видов.
    pub kinds: BTreeMap<Kind, u32>,
}

impl Age {
    pub fn tidy(mut self) -> Age {
        self.all = self.all.min(3650);
        self.kinds.values_mut().for_each(|d| *d = (*d).min(3650));
        self
    }
    pub fn limit(&self, kind: Kind) -> u32 {
        // Корзину человек уже наполнил сам, возраст вещей в ней ничего не решает.
        if kind == Kind::Trash { 0 } else { *self.kinds.get(&kind).unwrap_or(&self.all) }
    }
    /// Неизвестная дата не доказывает, что вещь старая.
    pub fn young(&self, kind: Kind, mtime: u32, now: i64) -> bool {
        let days = self.limit(kind) as i64;
        days > 0 && (mtime == 0 || now - (mtime as i64) < days * 86_400)
    }
    /// Слишком свежее не отмечаем и не предлагаем.
    pub fn apply(&self, items: &mut [Item], now: i64) {
        for i in items {
            i.young = self.young(i.kind, i.mtime, now);
            i.picked &= !i.young;
        }
    }
}
