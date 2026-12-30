//! Автоочистка: какие находки подходят под правило человека. Сама ничего не удаляет.
use crate::junk::{Item, Kind, Level};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct Auto {
    pub on: bool,
    /// Не менялось столько дней. 0 — условие выключено.
    pub days: u32,
    /// Свободно меньше стольких гигабайт. 0 — условие выключено.
    pub free_gb: u32,
}
impl Default for Auto {
    fn default() -> Auto {
        Auto { on: false, days: 30, free_gb: 0 }
    }
}
impl Auto {
    pub fn tidy(mut self) -> Auto {
        self.days = if self.days == 0 { 0 } else { self.days.clamp(7, 365) };
        self.free_gb = self.free_gb.min(2000);
        self
    }
}

/// Только то, что создаётся заново само. Worktrees, история агентов, архивы и Корзина сюда не входят.
/// Окружения Python тоже: пакеты в них могли поставить руками, и списка нигде нет.
fn allowed(i: &Item) -> bool {
    i.level == Level::Safe
        && i.busy.is_none()
        && !i.young
        && i.what.code != "what.venv"
        && matches!(i.kind, Kind::AppCache | Kind::DevCache | Kind::Xcode | Kind::Artifact | Kind::Logs)
}

pub fn choose(items: &[Item], rule: &Auto, free: u64, now: i64) -> Vec<Item> {
    let trees: Vec<String> = items.iter().filter(|i| i.kind == Kind::Worktree).map(|i| format!("{}/", i.path)).collect();
    let in_tree = |i: &Item| trees.iter().any(|t| i.path.starts_with(t));
    let mut v: Vec<&Item> = items.iter().filter(|i| allowed(i) && !in_tree(i)).collect();
    v.sort_by_key(|i| std::cmp::Reverse(i.size));
    let mut lack = (rule.free_gb as u64 * 1_000_000_000).saturating_sub(free);
    let mut out: Vec<Item> = Vec::new();
    for i in v {
        let old = rule.days > 0 && now - i.mtime as i64 > rule.days as i64 * 86_400;
        if !old && lack == 0 {
            continue;
        }
        // Вложенное уйдёт вместе с родителем.
        if out.iter().any(|o| i.path.starts_with(&format!("{}/", o.path))) {
            continue;
        }
        lack = lack.saturating_sub(i.size);
        out.push(i.clone());
    }
    out
}
