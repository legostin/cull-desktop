//! Запуск чужих программ, которые могут зависнуть: ждём не дольше срока.
use crate::msg::Msg;
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Вывод программы. Ошибка: её собственный текст или то, что она не ответила вовремя.
pub fn output(cmd: &mut Command, secs: u64) -> Result<Vec<u8>, Msg> {
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(Msg::os)?;
    // Читаем отдельно: иначе программа встанет, заполнив буфер, а мы будем ждать её конца.
    let read = |r: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut v = Vec::new();
            if let Some(mut r) = r {
                let _ = r.read_to_end(&mut v);
            }
            v
        })
    };
    let out = read(child.stdout.take().map(|r| Box::new(r) as _));
    let err = read(child.stderr.take().map(|r| Box::new(r) as _));
    let end = Instant::now() + Duration::from_secs(secs);
    let status = loop {
        if let Some(s) = child.try_wait().map_err(Msg::os)? {
            break s;
        }
        if Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            return Err("err.timeout".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    if status.success() {
        return Ok(out);
    }
    let text = String::from_utf8_lossy(&err);
    Err(Msg::os(text.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("?").trim()))
}

/// «2026-12-29T16:41:18Z» в секунды. Дробная часть и пояс для счёта дней не важны. 0: даты нет.
pub fn moment(s: &str) -> u32 {
    let n = |r: std::ops::Range<usize>| s.get(r).and_then(|x| x.parse::<i64>().ok());
    let (Some(y), Some(m), Some(d)) = (n(0..4), n(5..7), n(8..10)) else { return 0 };
    if y < 1971 || !(1..=12).contains(&m) {
        return 0;
    }
    // Дни от начала эпохи: год считаем с марта, чтобы високосный день был последним.
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + d - 1 - 719_468;
    let secs = n(11..13).unwrap_or(0) * 3600 + n(14..16).unwrap_or(0) * 60 + n(17..19).unwrap_or(0);
    (days * 86_400 + secs).clamp(0, u32::MAX as i64) as u32
}
