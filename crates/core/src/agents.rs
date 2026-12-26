//! Сколько места занимают ИИ-агенты: Claude Code, Codex и другие.
use crate::tree::*;
use serde::Serialize;
use std::collections::HashMap;

struct Known {
    id: &'static str,
    name: &'static str,
    /// Первая папка главная: её рост и показываем в уведомлении.
    homes: &'static [&'static str],
}
const KNOWN: &[Known] = &[
    Known {
        id: "claude",
        name: "Claude",
        homes: &[".claude", ".local/share/claude", "Library/Application Support/Claude", "Library/Caches/claude-cli-nodejs"],
    },
    Known { id: "codex", name: "Codex", homes: &[".codex", "Library/Application Support/Codex", "Library/Caches/com.openai.codex"] },
    Known { id: "cursor", name: "Cursor", homes: &[".cursor", "Library/Application Support/Cursor"] },
    Known { id: "gemini", name: "Gemini CLI", homes: &[".gemini"] },
    Known { id: "copilot", name: "Copilot CLI", homes: &[".copilot"] },
    Known { id: "opencode", name: "OpenCode", homes: &[".local/share/opencode", ".config/opencode", ".cache/opencode"] },
    Known { id: "windsurf", name: "Windsurf", homes: &[".codeium", ".windsurf", "Library/Application Support/Windsurf"] },
    Known { id: "amp", name: "Amp", homes: &[".local/share/amp", ".cache/amp"] },
    Known { id: "orca", name: "Orca", homes: &["orca", ".orca", "Library/Application Support/orca"] },
];

/// Чем занята папка агента.
fn part(agent: &str, name: &str) -> &'static str {
    let low = name.to_lowercase();
    match (agent, low.as_str()) {
        (_, "worktrees" | "workspaces") => "worktrees",
        ("claude", "projects" | "claude-code-sessions" | "local-agent-mode-sessions" | "file-history" | "todos") => "history",
        ("codex", "sessions" | "archived_sessions") => "history",
        ("codex", n) if n.starts_with("thread_history") || n.starts_with("state_") => "history",
        ("claude", "vm_bundles" | "claude-code-vm") => "vm",
        ("claude", "claude-code" | "versions") => "program",
        (_, "chats" | "history" | "session-state" | "storage" | "snapshot") => "history",
        (_, n) if n.contains("cache") || n.starts_with("log") || n == "tmp" || n == ".tmp" => "cache",
        _ => "other",
    }
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Part {
    pub kind: &'static str,
    pub size: u64,
}
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Project {
    /// Папка с историей сессий.
    pub path: String,
    /// Проект, к которому она относится, если он нашёлся на диске.
    pub project: Option<String>,
    pub name: String,
    pub size: u64,
    pub mtime: u32,
}
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Agent {
    pub id: &'static str,
    pub name: &'static str,
    pub path: String,
    pub size: u64,
    pub parts: Vec<Part>,
    pub worktrees: Vec<(String, u64)>,
    pub projects: Vec<Project>,
}

/// Claude Code называет папку истории путём проекта, где всё, кроме букв и цифр, заменено дефисом.
fn encode(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

/// Находит настоящую папку по такому имени. Имя неоднозначно, поэтому сверяемся с деревом.
pub fn decode(t: &Tree, name: &str) -> Option<String> {
    fn walk(t: &Tree, at: u32, rest: &str) -> Option<u32> {
        if rest.is_empty() {
            return Some(at);
        }
        let rest = rest.strip_prefix('-')?;
        t.children(at).filter(|&c| t.nodes[c as usize].is_dir()).find_map(|c| {
            let tail = rest.strip_prefix(encode(t.name(c)).as_str())?;
            walk(t, c, tail)
        })
    }
    (!t.nodes.is_empty()).then(|| walk(t, 0, name)).flatten().map(|i| t.path(i))
}

/// Worktree, который завёл агент: такие лежат в его собственной папке.
pub fn owner(path: &str) -> Option<&'static str> {
    const MARKS: &[(&str, &str)] = &[
        ("/.claude/worktrees/", "claude"),
        ("/.codex/worktrees/", "codex"),
        ("/.cursor/worktrees/", "cursor"),
        ("/orca/workspaces/", "orca"),
    ];
    MARKS.iter().find(|m| path.contains(m.0)).map(|m| m.1)
}

/// `worktrees` — все рабочие деревья git с размерами.
pub fn find(t: &Tree, home: &str, worktrees: &[(String, u64)]) -> Vec<Agent> {
    let mut out = Vec::new();
    for k in KNOWN {
        let mut parts: HashMap<&'static str, u64> = HashMap::new();
        let mut path = None;
        for dir in k.homes {
            let full = format!("{home}/{dir}");
            let Some(id) = t.find(&full) else { continue };
            path.get_or_insert(full);
            // Папка кеша целиком: внутри уже нечего различать.
            if dir.to_lowercase().contains("cache") {
                *parts.entry("cache").or_default() += t.nodes[id as usize].size;
                continue;
            }
            let mut rest = t.nodes[id as usize].size;
            for c in t.children(id) {
                let s = t.nodes[c as usize].size;
                rest = rest.saturating_sub(s);
                *parts.entry(part(k.id, t.name(c))).or_default() += s;
            }
            *parts.entry("other").or_default() += rest;
        }
        // Деревья внутри проектов. Те, что в собственной папке агента, уже посчитаны выше.
        let mine: Vec<(String, u64)> = worktrees.iter().filter(|w| owner(&w.0) == Some(k.id)).cloned().collect();
        for (p, s) in &mine {
            // Дерево внутри другого дерева уже вошло в его размер.
            let nested = mine.iter().any(|o| p.starts_with(&format!("{}/", o.0)));
            if !nested && !k.homes.iter().any(|h| p.starts_with(&format!("{home}/{h}/"))) {
                *parts.entry("worktrees").or_default() += s;
            }
        }
        let size: u64 = parts.values().sum();
        if size < BIG {
            continue;
        }
        let mut parts: Vec<Part> =
            parts.into_iter().filter(|p| p.1 > 0).map(|(kind, size)| Part { kind, size }).collect();
        parts.sort_by_key(|p| std::cmp::Reverse(p.size));
        let projects = if k.id == "claude" { projects(t, home) } else { vec![] };
        let path = path.or_else(|| mine.first().map(|w| w.0.clone())).unwrap_or_default();
        out.push(Agent { id: k.id, name: k.name, path, size, parts, worktrees: mine, projects });
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.size));
    out
}

/// История Claude Code по проектам.
pub fn projects(t: &Tree, home: &str) -> Vec<Project> {
    let Some(id) = t.find(&format!("{home}/.claude/projects")) else { return vec![] };
    let mut v: Vec<Project> = t
        .children(id)
        .filter(|&c| t.nodes[c as usize].is_dir() && t.nodes[c as usize].size >= BIG)
        .map(|c| {
            let project = decode(t, t.name(c));
            let name = project.as_deref().and_then(|p| p.rsplit('/').next()).unwrap_or(t.name(c)).to_string();
            Project { path: t.path(c), project, name, size: t.nodes[c as usize].size, mtime: t.nodes[c as usize].mtime }
        })
        .collect();
    v.sort_by_key(|p| std::cmp::Reverse(p.size));
    v
}
