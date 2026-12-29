//! Раскладка карты диска: квадраты, вложенные друг в друга.
use crate::tree::*;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Serialize, Debug, Clone)]
pub struct Rect {
    /// Пусто у суммы мелочи, которую отдельно не видно.
    pub name: String,
    /// Место вне дерева: "system" или "hidden".
    pub tag: Option<&'static str>,
    /// Номер внешнего прямоугольника, -1 у верхнего уровня.
    pub up: i32,
    pub depth: u8,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub size: u64,
    pub dir: bool,
    /// 0 — обычное, 1 — на проверку, 2 — можно удалить.
    pub junk: u8,
    /// Защищено само или лежит внутри защищённого.
    pub held: bool,
}

const HEAD: f32 = 18.0;
const LIMIT: usize = 4000;

pub fn treemap(t: &Tree, root: u32, w: f32, h: f32, junk: &HashMap<u32, u8>, extra: &[(&'static str, u64)], held: &dyn Fn(u32) -> bool) -> Vec<Rect> {
    let mut out: Vec<Rect> = Vec::new();
    // Идём вширь: если упрёмся в предел, пропадут самые глубокие, а не соседние.
    let mut queue = std::collections::VecDeque::from([(root, -1i32, 0u8, [0.0, 0.0, w, h], 0u8, held(root))]);
    while let Some((id, up, depth, [x, y, w, h], mark, kept)) = queue.pop_front() {
        let n = &t.nodes[id as usize];
        let extra = if up < 0 { extra } else { &[] };
        let mut kids: Vec<(u64, Option<u32>, Option<&'static str>)> = t
            .children(id)
            .map(|c| (t.nodes[c as usize].size, Some(c), None))
            .chain(extra.iter().map(|e| (e.1, None, Some(e.0))))
            .filter(|k| k.0 > 0)
            .collect();
        kids.sort_unstable_by_key(|k| std::cmp::Reverse(k.0));
        let total: u64 = kids.iter().map(|k| k.0).sum::<u64>() + n.own;
        if total == 0 || w < 4.0 || h < 4.0 {
            continue;
        }
        let scale = (w as f64 * h as f64) / total as f64;
        let cut = kids.iter().position(|k| (k.0 as f64 * scale) < 24.0).unwrap_or(kids.len());
        let rest = kids.split_off(cut).iter().map(|k| k.0).sum::<u64>() + n.own;
        if rest > 0 {
            let at = kids.partition_point(|k| k.0 >= rest);
            kids.insert(at, (rest, None, None));
        }
        let areas: Vec<f64> = kids.iter().map(|k| k.0 as f64 * scale).collect();
        for ((size, c, tag), [rx, ry, rw, rh]) in kids.into_iter().zip(squarify(&areas, x, y, w, h)) {
            if out.len() >= LIMIT {
                return out;
            }
            if rw < 2.0 || rh < 2.0 {
                continue;
            }
            let dir = c.is_some_and(|c| t.nodes[c as usize].is_dir());
            let safe = kept || c.is_some_and(held);
            let m = if safe { 0 } else { c.and_then(|c| junk.get(&c).copied()).unwrap_or(0).max(mark) };
            out.push(Rect {
                name: c.map(|c| t.name(c).to_string()).unwrap_or_default(),
                tag,
                up,
                depth,
                x: rx,
                y: ry,
                w: rw,
                h: rh,
                size,
                dir,
                junk: m,
                held: safe,
            });
            if let Some(c) = c.filter(|_| dir && rw > 28.0 && rh > HEAD + 16.0) {
                let inner = [rx + 2.0, ry + HEAD, rw - 4.0, rh - HEAD - 2.0];
                queue.push_back((c, out.len() as i32 - 1, depth + 1, inner, m, safe));
            }
        }
    }
    out
}

/// Squarified treemap: ряд растёт, пока прямоугольники становятся ближе к квадрату.
fn squarify(areas: &[f64], x: f32, y: f32, w: f32, h: f32) -> Vec<[f32; 4]> {
    let (mut x, mut y, mut w, mut h) = (x as f64, y as f64, w as f64, h as f64);
    let mut out = Vec::with_capacity(areas.len());
    let mut i = 0;
    while i < areas.len() {
        let side = w.min(h).max(1e-6);
        let (mut sum, mut worst, mut j) = (0.0, f64::INFINITY, i);
        while j < areas.len() {
            let s = sum + areas[j];
            let r = (side * side * areas[i] / (s * s)).max(s * s / (side * side * areas[j].max(1e-9)));
            if r > worst {
                break;
            }
            (sum, worst) = (s, r);
            j += 1;
        }
        let thick = sum / side;
        let mut at = 0.0;
        for a in &areas[i..j] {
            let len = a / thick.max(1e-9);
            out.push(if w >= h {
                [x, y + at, thick, len]
            } else {
                [x + at, y, len, thick]
            });
            at += len;
        }
        if w >= h {
            x += thick;
            w = (w - thick).max(0.0);
        } else {
            y += thick;
            h = (h - thick).max(0.0);
        }
        i = j;
    }
    out.into_iter().map(|r| r.map(|v| v as f32)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fills_area_without_overlap() {
        let a = [600.0, 600.0, 400.0, 300.0, 200.0, 200.0, 100.0];
        let r = squarify(&a, 0.0, 0.0, 60.0, 40.0);
        for (i, p) in r.iter().enumerate() {
            assert!((p[2] as f64 * p[3] as f64 - a[i]).abs() < 0.1);
            assert!(p[0] + p[2] <= 60.01 && p[1] + p[3] <= 40.01);
            for q in &r[i + 1..] {
                let apart = p[0] + p[2] <= q[0] + 0.01 || q[0] + q[2] <= p[0] + 0.01
                    || p[1] + p[3] <= q[1] + 0.01 || q[1] + q[3] <= p[1] + 0.01;
                assert!(apart);
            }
        }
    }
}
