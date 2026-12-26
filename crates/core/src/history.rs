//! История занятого места в SQLite.
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::path::Path;

pub struct History(Connection);

#[derive(Serialize, Debug, PartialEq, Clone)]
pub struct Point {
    pub ts: i64,
    pub value: u64,
}

/// Запись журнала очисток.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Removed {
    pub id: i64,
    pub ts: i64,
    pub how: String,
    pub path: String,
    pub size: u64,
    /// Место в Корзине. Пусто — удалено навсегда.
    pub back: Option<String>,
    #[serde(skip)]
    pub ino: u64,
    pub restored: Option<i64>,
    /// Архив в облаке, из которого это можно вернуть.
    pub away: Option<crate::pack::Away>,
}

type R<T> = rusqlite::Result<T>;

impl History {
    pub fn open(file: &Path) -> R<History> {
        Self::init(Connection::open(file)?)
    }
    pub fn memory() -> R<History> {
        Self::init(Connection::open_in_memory()?)
    }
    fn init(c: Connection) -> R<History> {
        c.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;
             CREATE TABLE IF NOT EXISTS sample(key TEXT, ts INTEGER, value INTEGER, PRIMARY KEY(key,ts)) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS folder(path TEXT PRIMARY KEY, added INTEGER);
             CREATE TABLE IF NOT EXISTS dirs(ts INTEGER, path TEXT, size INTEGER, PRIMARY KEY(ts,path)) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS alert(ts INTEGER, path TEXT, before INTEGER, now INTEGER, json TEXT);
             CREATE TABLE IF NOT EXISTS removed(id INTEGER PRIMARY KEY, ts INTEGER, how TEXT, path TEXT, size INTEGER, back TEXT, ino INTEGER, restored INTEGER, away TEXT);
             CREATE TABLE IF NOT EXISTS setting(key TEXT PRIMARY KEY, value TEXT);",
        )?;
        // В журнале прежних версий этого столбца нет.
        if c.prepare("SELECT away FROM removed").is_err() {
            c.execute_batch("ALTER TABLE removed ADD COLUMN away TEXT")?;
        }
        Ok(History(c))
    }

    /// Ключ "disk" — диск целиком, иначе путь отслеживаемой папки.
    pub fn record(&self, key: &str, ts: i64, value: u64) -> R<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO sample VALUES(?,?,?)",
            params![key, ts, value as i64],
        )?;
        Ok(())
    }

    /// Точки за период, прорежённые до `max` штук: в каждом отрезке берётся последняя.
    pub fn series(&self, key: &str, since: i64, max: i64) -> R<Vec<Point>> {
        let now: Option<i64> = self
            .0
            .query_row("SELECT max(ts) FROM sample WHERE key=?", [key], |r| r.get(0))
            .optional()?
            .flatten();
        let first: Option<i64> = self.0.query_row(
            "SELECT min(ts) FROM sample WHERE key=? AND ts>=?",
            params![key, since],
            |r| r.get(0),
        )?;
        let (Some(now), Some(first)) = (now, first) else { return Ok(vec![]) };
        let step = ((now - first) / max.max(1)).max(1);
        let mut q = self.0.prepare_cached(
            "SELECT max(ts), value FROM sample WHERE key=? AND ts>=? GROUP BY (ts-?)/? ORDER BY 1",
        )?;
        q.query_map(params![key, since, first, step], |r| {
            Ok(Point { ts: r.get(0)?, value: r.get::<_, i64>(1)? as u64 })
        })?
        .collect()
    }

    pub fn add_folder(&self, path: &str, ts: i64) -> R<()> {
        self.0.execute("INSERT OR IGNORE INTO folder VALUES(?,?)", params![path, ts])?;
        Ok(())
    }
    pub fn remove_folder(&self, path: &str) -> R<()> {
        self.0.execute("DELETE FROM folder WHERE path=?", [path])?;
        self.0.execute("DELETE FROM sample WHERE key=?", [path])?;
        Ok(())
    }
    pub fn folders(&self) -> R<Vec<String>> {
        self.0
            .prepare_cached("SELECT path FROM folder ORDER BY added, path")?
            .query_map([], |r| r.get(0))?
            .collect()
    }

    pub fn get(&self, key: &str) -> R<Option<String>> {
        self.0.query_row("SELECT value FROM setting WHERE key=?", [key], |r| r.get(0)).optional()
    }
    pub fn set(&self, key: &str, value: &str) -> R<()> {
        self.0.execute("INSERT OR REPLACE INTO setting VALUES(?,?)", params![key, value])?;
        Ok(())
    }

    /// Запоминает размеры крупных папок, чтобы потом показать, что выросло.
    pub fn record_dirs(&mut self, ts: i64, dirs: &[(String, u64)]) -> R<()> {
        const DAY: i64 = 86_400;
        let tx = self.0.transaction()?;
        {
            let mut q = tx.prepare_cached("INSERT OR REPLACE INTO dirs VALUES(?,?,?)")?;
            for (p, s) in dirs {
                q.execute(params![ts, p, *s as i64])?;
            }
        }
        // Последние двое суток храним подробно, дальше один снимок в день, всего 35 дней.
        tx.execute(
            "DELETE FROM dirs WHERE ts<?1 OR (ts<?2 AND ts NOT IN (SELECT min(ts) FROM dirs GROUP BY ts/86400))",
            [ts - 35 * DAY, ts - 2 * DAY],
        )?;
        // Историю объёма старше месяца прореживаем до точки в час, старше года удаляем.
        tx.execute("DELETE FROM sample WHERE ts<?", [ts - 366 * DAY])?;
        tx.execute(
            "DELETE FROM sample WHERE ts<? AND (key,ts) NOT IN (SELECT key,max(ts) FROM sample GROUP BY key,ts/3600)",
            [ts - 31 * DAY],
        )?;
        tx.commit()
    }

    pub fn last_dirs(&self) -> R<Option<i64>> {
        self.0.query_row("SELECT max(ts) FROM dirs", [], |r| r.get(0))
    }

    /// Снимок, сделанный не позже `ts`, а если такого ещё нет — самый старый.
    pub fn dirs_at(&self, ts: i64) -> R<Option<(i64, Vec<(String, u64)>)>> {
        let base: Option<i64> = self.0.query_row(
            "SELECT coalesce((SELECT max(ts) FROM dirs WHERE ts<=?), (SELECT min(ts) FROM dirs))",
            [ts],
            |r| r.get(0),
        )?;
        let Some(base) = base else { return Ok(None) };
        let v = self
            .0
            .prepare_cached("SELECT path,size FROM dirs WHERE ts=?")?
            .query_map([base], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64)))?
            .collect::<R<Vec<_>>>()?;
        Ok(Some((base, v)))
    }

    /// После смены прав доступа старые размеры сравнивать не с чем.
    pub fn forget_dirs(&self) -> R<()> {
        self.0.execute("DELETE FROM dirs", [])?;
        Ok(())
    }

    pub fn add_alert(&self, ts: i64, path: &str, before: u64, now: u64, json: &str) -> R<()> {
        self.0.execute(
            "INSERT INTO alert(ts,path,before,now,json) VALUES(?,?,?,?,?)",
            params![ts, path, before as i64, now as i64, json],
        )?;
        self.0.execute("DELETE FROM alert WHERE ts<?", [ts - 90 * 86_400])?;
        Ok(())
    }

    /// Последнее предупреждение о папке: время и размер, о котором уже сказали.
    pub fn last_alert(&self, path: &str) -> R<Option<(i64, u64)>> {
        self.0
            .query_row("SELECT ts,now FROM alert WHERE path=? ORDER BY ts DESC LIMIT 1", [path], |r| {
                Ok((r.get(0)?, r.get::<_, i64>(1)? as u64))
            })
            .optional()
    }

    /// Записывает удалённое в журнал. `how` — откуда удаляли.
    pub fn add_removed(&mut self, ts: i64, how: &str, list: &[crate::clean::Outcome]) -> R<()> {
        let tx = self.0.transaction()?;
        for o in list.iter().filter(|o| o.error.is_none()) {
            let (back, ino) = o.back.clone().unzip();
            tx.execute(
                "INSERT INTO removed(ts,how,path,size,back,ino) VALUES(?,?,?,?,?,?)",
                params![ts, how, o.path, o.size as i64, back, ino.map(|i| i as i64)],
            )?;
        }
        tx.execute("DELETE FROM removed WHERE ts<? AND away IS NULL", [ts - 366 * 86_400])?;
        tx.commit()
    }
    /// Запоминает, где в облаке лежит только что выгруженное.
    pub fn set_away(&self, path: &str, away: &crate::pack::Away) -> R<()> {
        let json = serde_json::to_string(away).unwrap_or_default();
        self.0.execute("UPDATE removed SET away=? WHERE id=(SELECT MAX(id) FROM removed WHERE path=? AND how='cloud')", params![json, path])?;
        Ok(())
    }
    pub fn removed(&self, limit: i64) -> R<Vec<Removed>> {
        self.0
            .prepare_cached("SELECT id,ts,how,path,size,back,ino,restored,away FROM removed ORDER BY id DESC LIMIT ?")?
            .query_map([limit], |r| {
                Ok(Removed {
                    id: r.get(0)?,
                    ts: r.get(1)?,
                    how: r.get(2)?,
                    path: r.get(3)?,
                    size: r.get::<_, i64>(4)? as u64,
                    back: r.get(5)?,
                    ino: r.get::<_, Option<i64>>(6)?.unwrap_or(0) as u64,
                    restored: r.get(7)?,
                    away: r.get::<_, Option<String>>(8)?.and_then(|s| serde_json::from_str(&s).ok()),
                })
            })?
            .collect()
    }
    pub fn set_restored(&self, id: i64, ts: i64) -> R<()> {
        self.0.execute("UPDATE removed SET restored=? WHERE id=?", [ts, id])?;
        Ok(())
    }

    /// Время и JSON последних предупреждений.
    pub fn alerts(&self, limit: i64) -> R<Vec<(i64, String)>> {
        self.0
            .prepare_cached("SELECT ts,json FROM alert ORDER BY ts DESC LIMIT ?")?
            .query_map([limit], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect()
    }
}

/// Когда закончится место.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Forecast {
    /// Замеров пока мало. Сколько ещё дней нужно.
    Early { days: u32 },
    /// Занятое место не растёт или растёт очень медленно.
    Steady,
    Full { days: u32, per_day: u64 },
}

/// Прямая по замерам. Меньше трёх дней истории — не прогноз, а гадание.
pub fn forecast(points: &[Point], free: u64) -> Forecast {
    const NEED: i64 = 3 * 86_400;
    let span = points.first().zip(points.last()).map_or(0, |(a, b)| b.ts - a.ts);
    if span < NEED || points.len() < 10 {
        return Forecast::Early { days: ((NEED - span) as f64 / 86_400.0).ceil().max(1.0) as u32 };
    }
    let t0 = points[0].ts;
    let n = points.len() as f64;
    let mx = points.iter().map(|p| (p.ts - t0) as f64).sum::<f64>() / n;
    let my = points.iter().map(|p| p.value as f64).sum::<f64>() / n;
    let (mut xy, mut xx) = (0.0, 0.0);
    for p in points {
        let dx = (p.ts - t0) as f64 - mx;
        xy += dx * (p.value as f64 - my);
        xx += dx * dx;
    }
    let per_day = xy / xx * 86_400.0;
    let days = free as f64 / per_day;
    if per_day > 50e6 && days < 365.0 {
        Forecast::Full { days: days.round() as u32, per_day: per_day as u64 }
    } else {
        Forecast::Steady
    }
}
