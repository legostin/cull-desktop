//! Репозиторий одним архивом. Облака ломают .git: их путают ссылки, права и тысячи мелких файлов, которые
//! приходят вразнобой. Обычный .tar.gz проходит целиком и открывается на любом Mac без этой программы.
//! Архив делает системный tar, а мы читаем его обратно и сверяем с диском каждый файл до байта.
use crate::msg::Msg;
use crate::{clean, hash};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// Столько места на диске оставляем нетронутым, пока пишем архив.
const SPARE: u64 = 2_000_000_000;
const BUF: usize = 1 << 20;

#[derive(Clone, PartialEq, Debug)]
enum What {
    Dir,
    File,
    Link(PathBuf),
}

#[derive(Clone, PartialEq, Debug)]
struct Entry {
    what: What,
    len: u64,
    ino: u64,
    mode: u32,
    mtime: (i64, i64),
    /// Меняется при любой правке, даже если время файла вернули назад.
    ctime: (i64, i64),
}

/// Всё, что лежит в папке. По нему же узнаём, не изменилась ли она за время отправки.
#[derive(Clone, PartialEq, Debug)]
pub struct Look(HashMap<PathBuf, Entry>);
impl Look {
    pub fn size(&self) -> u64 {
        self.0.values().map(|e| e.len).sum()
    }
    /// Отпечаток: по нему после перезапуска видно, что папка та же и готовый архив ещё годится.
    pub fn mark(&self) -> String {
        let mut v: Vec<_> = self.0.iter().collect();
        v.sort_by_key(|x| x.0);
        hash::mark(v)
    }
    /// Файлы «._имя» tar принимает за свои служебные, тогда дополнительные признаки macOS в архив не кладём.
    fn plain(&self) -> bool {
        self.0.keys().any(|p| p.file_name().is_some_and(|n| n.as_bytes().starts_with(b"._")))
    }
}

pub fn look(src: &Path) -> Result<Look, Msg> {
    let mut out = HashMap::new();
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let full = at(src, &rel);
        let m = std::fs::symlink_metadata(&full).map_err(Msg::os)?;
        let t = m.file_type();
        let what = if t.is_dir() {
            for e in std::fs::read_dir(&full).map_err(Msg::os)? {
                stack.push(rel.join(e.map_err(Msg::os)?.file_name()));
            }
            What::Dir
        } else if t.is_symlink() {
            What::Link(std::fs::read_link(&full).map_err(Msg::os)?)
        } else if t.is_file() {
            What::File
        } else {
            continue; // сокеты работающих программ, данных в них нет
        };
        let len = if what == What::File { m.len() } else { 0 };
        out.insert(rel, Entry { what, len, ino: m.ino(), mode: m.mode() & 0o777, mtime: (m.mtime(), m.mtime_nsec()), ctime: (m.ctime(), m.ctime_nsec()) });
    }
    Ok(Look(out))
}

fn at(src: &Path, rel: &Path) -> PathBuf {
    if rel.as_os_str().is_empty() { src.to_path_buf() } else { src.join(rel) }
}

/// Рабочие копии git ссылаются друг на друга полным путём: без одной половины вторая не работает,
/// пока первая не вернётся на прежнее место.
pub fn ties(src: &Path, look: &Look) -> Result<Vec<&'static str>, Msg> {
    let mut notes = Vec::new();
    let root = src.canonicalize().map_err(Msg::os)?;
    let outside = |p: &Path| p.canonicalize().is_ok_and(|p| !p.starts_with(&root));
    for (rel, e) in look.0.iter().filter(|x| x.0.file_name().is_some_and(|n| n == ".git")) {
        let git = at(src, rel);
        if e.what == What::File {
            let text = std::fs::read_to_string(&git).unwrap_or_default();
            if let Some(dir) = text.trim().strip_prefix("gitdir:")
                && outside(&git.parent().unwrap_or(src).join(dir.trim()))
            {
                notes.push("cloud.worktree");
            }
        }
        for w in std::fs::read_dir(git.join("worktrees")).into_iter().flatten().flatten() {
            let to = std::fs::read_to_string(w.path().join("gitdir")).unwrap_or_default();
            if !to.trim().is_empty() && outside(Path::new(to.trim())) {
                notes.push("cloud.has_trees");
            }
        }
    }
    notes.sort();
    notes.dedup();
    Ok(notes)
}

/// Где лежит выгруженное и как убедиться, что вернулось то же самое.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Away {
    pub place: String,
    pub at: String,
    pub id: Option<String>,
    pub sum: String,
    pub plain: bool,
}

pub struct Packed {
    pub file: PathBuf,
    pub len: u64,
    pub sum: String,
    pub plain: bool,
}

/// Дочерняя программа, которая не переживёт отмену или ошибку.
struct Kid(Child);
impl Drop for Kid {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
impl Kid {
    fn run(c: &mut Command) -> Result<Kid, Msg> {
        // Без языка tar не знает, как записать имена с кириллицей.
        c.env("LC_ALL", "en_US.UTF-8").env_remove("TAR_READER_OPTIONS").env_remove("TAR_WRITER_OPTIONS").env_remove("GZIP");
        c.spawn().map(Kid).map_err(Msg::os)
    }
    fn end(&mut self) -> Result<(), Msg> {
        match self.0.wait() {
            Ok(s) if s.success() => Ok(()),
            _ => Err("cloud.pack_bad".into()),
        }
    }
}

fn unzip(file: &Path) -> Result<Kid, Msg> {
    let from = File::open(file).map_err(Msg::os)?;
    Kid::run(Command::new("/usr/bin/gzip").arg("-dc").stdin(from).stdout(Stdio::piped()).stderr(Stdio::null()))
}

fn free(dir: &Path) -> u64 {
    crate::sys::disk_space(&dir.to_string_lossy()).map_or(u64::MAX, |d| d.free)
}

/// Сжимает поток по кускам на нескольких ядрах. Куски идут друг за другом, и вместе это обычный gzip:
/// его открывают и системный tar, и прежние версии программы. `step` получает размер каждого куска до сжатия.
/// Возвращает контрольную сумму и длину того, что записано.
fn squeeze(mut from: impl Read, mut to: impl Write, mut step: impl FnMut(u64) -> Result<(), Msg>) -> Result<(String, u64), Msg> {
    let (mut sums, mut len) = (hash::Sums::new(), 0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8);
    let zip = |b: &[u8]| -> std::io::Result<Vec<u8>> {
        let mut z = flate2::write::GzEncoder::new(Vec::with_capacity(b.len() / 2), flate2::Compression::new(1));
        z.write_all(b)?;
        z.finish()
    };
    let mut first = true;
    std::thread::scope(|s| -> Result<(), Msg> {
        let mut busy = std::collections::VecDeque::new();
        let mut end = false;
        loop {
            while !end && busy.len() < threads {
                let mut b = Vec::with_capacity(4 * BUF);
                (&mut from).take(4 * BUF as u64).read_to_end(&mut b).map_err(Msg::os)?;
                end = b.len() < 4 * BUF;
                if !b.is_empty() || first {
                    first = false;
                    busy.push_back((b.len() as u64, s.spawn(move || zip(&b))));
                }
            }
            let Some((n, job)) = busy.pop_front() else { return Ok(()) };
            let z = job.join().map_err(|_| "cloud.pack_bad")?.map_err(Msg::os)?;
            to.write_all(&z).map_err(Msg::os)?;
            sums.add(&z);
            len += z.len() as u64;
            step(n)?;
        }
    })?;
    Ok((hash::hex(&sums.end().0), len))
}

/// Собирает архив в `dir` и проверяет его. `step` получает название этапа, сколько байт пройдено и сколько всего.
pub fn pack(src: &Path, look: &Look, dir: &Path, cancelled: &dyn Fn() -> bool, mut step: impl FnMut(&'static str, u64, u64)) -> Result<Packed, Msg> {
    let name = src.file_name().ok_or("err.path")?;
    let parent = src.parent().ok_or("err.path")?;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(Msg::os)?;
    let mut file = dir.join(name).into_os_string();
    file.push(".tar.gz");
    let file = PathBuf::from(file);
    let _ = std::fs::remove_file(&file);
    let (total, plain) = (look.size(), look.plain());
    let result = (|| {
        let out = File::options().write(true).create_new(true).mode(0o600).open(&file).map_err(Msg::os)?;
        // Список передаём сами: в архив попадёт ровно то, что потом сверим.
        let mut list = Vec::new();
        let mut order: Vec<&PathBuf> = look.0.keys().collect();
        order.sort();
        for rel in order {
            list.extend(b"./");
            list.extend(at(Path::new(name), rel).as_os_str().as_bytes());
            list.push(0);
        }
        let mut tar = Kid::run(Command::new("/usr/bin/tar").args(["--no-read-sparse", "--format", "pax", "-c", "-n", "--null"])
            .arg(if plain { "--no-mac-metadata" } else { "--mac-metadata" }).args(["-f", "-", "-C"]).arg(parent).args(["-T", "-"])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()))?;
        let mut names = tar.0.stdin.take().ok_or("err.path")?;
        let feed = std::thread::spawn(move || names.write_all(&list));
        let from = tar.0.stdout.take().ok_or("err.path")?;
        let (mut done, mut asked) = (0u64, 0u64);
        let (sum, len) = squeeze(from, out, |n| {
            if cancelled() {
                return Err(Msg::new("cloud.cancelled"));
            }
            done += n;
            if done - asked > 64 * BUF as u64 || asked == 0 {
                asked = done;
                if free(dir) < SPARE {
                    return Err("cloud.no_local".into());
                }
            }
            step("pack", done.min(total), total);
            Ok(())
        })?;
        let _ = feed.join();
        tar.end()?;
        verify(&file, src, look, plain, cancelled, |n| step("check", n, total))?;
        if file.metadata().map_err(Msg::os)?.len() != len {
            return Err("cloud.pack_bad".into());
        }
        Ok(Packed { file: file.clone(), len, sum, plain })
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&file);
    }
    result
}

pub fn sum(file: &Path, cancelled: &dyn Fn() -> bool) -> Result<(String, u64), Msg> {
    let mut f = File::open(file).map_err(Msg::os)?;
    let (mut s, mut buf, mut len) = (hash::Sums::new(), vec![0; BUF], 0);
    loop {
        if cancelled() {
            return Err("cloud.cancelled".into());
        }
        match f.read(&mut buf).map_err(Msg::os)? {
            0 => return Ok((hash::hex(&s.end().0), len)),
            n => {
                s.add(&buf[..n]);
                len += n as u64;
            }
        }
    }
}

/// Читает архив обратно и сравнивает с папкой: те же имена, то же содержимое, те же ссылки и права, ничего лишнего.
fn verify(file: &Path, src: &Path, look: &Look, plain: bool, cancelled: &dyn Fn() -> bool, mut step: impl FnMut(u64)) -> Result<(), Msg> {
    let bad = || Msg::new("cloud.pack_bad");
    let name = src.file_name().ok_or("err.path")?;
    let mut gzip = unzip(file)?;
    let out = gzip.0.stdout.take().ok_or("err.path")?;
    let mut ar = tar::Archive::new(BufReader::with_capacity(BUF, out));
    let own = |p: &[u8]| -> Option<PathBuf> {
        let p = Path::new(std::ffi::OsStr::from_bytes(p.strip_prefix(b"./").unwrap_or(p)));
        p.strip_prefix(name).ok().map(Path::to_path_buf)
    };
    let (mut seen, mut done) = (0usize, 0u64);
    let (mut a, mut b) = (vec![0; BUF], vec![0; BUF]);
    for e in ar.entries().map_err(|_| bad())? {
        let mut e = e.map_err(|_| bad())?;
        let raw = e.path_bytes().into_owned();
        let Some((rel, want)) = own(&raw).and_then(|rel| Some((look.0.get(&rel)?, rel))).map(|(w, r)| (r, w)) else {
            // Дополнительные признаки macOS tar кладёт рядом отдельной записью.
            if !plain && raw.rsplit(|b| *b == b'/').next().is_some_and(|n| n.starts_with(b"._")) {
                continue;
            }
            return Err(bad());
        };
        let full = at(src, &rel);
        let kind = e.header().entry_type();
        let same = match &want.what {
            What::Dir => kind.is_dir(),
            What::Link(to) => kind.is_symlink() && e.link_name_bytes().is_some_and(|l| *l == *to.as_os_str().as_bytes()),
            // Второе имя того же файла: tar записывает только ссылку на первое.
            What::File if kind.is_hard_link() => {
                let first = e.link_name_bytes().and_then(|l| own(&l));
                done += want.len;
                first.and_then(|f| look.0.get(&f)).is_some_and(|f| f.ino == want.ino)
            }
            What::File => {
                let mut f = File::options().read(true).custom_flags(libc::O_NOFOLLOW).open(&full).map_err(|_| "cloud.changed")?;
                let mut left = want.len;
                let mut ok = kind.is_file() && e.size() == want.len;
                while ok && left > 0 {
                    if cancelled() {
                        return Err("cloud.cancelled".into());
                    }
                    let n = left.min(BUF as u64) as usize;
                    e.read_exact(&mut a[..n]).map_err(|_| bad())?;
                    f.read_exact(&mut b[..n]).map_err(|_| "cloud.changed")?;
                    ok = a[..n] == b[..n];
                    left -= n as u64;
                    done += n as u64;
                    step(done);
                }
                ok
            }
        };
        let mode = e.header().mode().map_err(|_| bad())? & 0o777;
        if !same || (mode != want.mode && !matches!(want.what, What::Link(_))) {
            // Либо файл правят прямо сейчас, либо архив неверен. В обоих случаях дальше нельзя.
            return Err(if self::look(src).is_ok_and(|now| now == *look) { bad() } else { "cloud.changed".into() });
        }
        seen += 1;
    }
    if seen == look.0.len() { gzip.end() } else { Err(bad()) }
}

/// Возвращает папку из архива на прежнее место. Сначала распаковывает рядом и сверяет, потом ставит одним движением.
pub fn unpack(file: &Path, to: &Path, away: &Away, cancelled: &dyn Fn() -> bool, mut step: impl FnMut(&'static str, u64, u64)) -> Result<(), Msg> {
    if std::fs::symlink_metadata(to).is_ok() {
        return Err("journal.taken".into());
    }
    if sum(file, cancelled)?.0 != away.sum {
        return Err("cloud.other".into());
    }
    let name = to.file_name().ok_or("err.path")?;
    let parent = to.parent().ok_or("err.path")?;
    std::fs::create_dir_all(parent).map_err(Msg::os)?;
    let tmp = parent.join(format!(".space-safer-{}", std::process::id()));
    std::fs::DirBuilder::new().mode(0o700).create(&tmp).map_err(Msg::os)?;
    let result = (|| {
        step("unpack", 0, 0);
        if away.plain {
            // Системный tar теряет файлы «._имя» при распаковке, поэтому такой архив разбираем сами.
            let mut gzip = unzip(file)?;
            let mut ar = tar::Archive::new(BufReader::with_capacity(BUF, gzip.0.stdout.take().ok_or("err.path")?));
            ar.set_preserve_permissions(true);
            ar.set_overwrite(false);
            ar.unpack(&tmp).map_err(Msg::os)?;
            gzip.end()?;
        } else {
            let mut t = Kid::run(Command::new("/usr/bin/tar").args(["-x", "-p", "-f"]).arg(file).arg("-C").arg(&tmp).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()))?;
            while t.0.try_wait().map_err(Msg::os)?.is_none() {
                if cancelled() {
                    return Err(Msg::new("cloud.cancelled"));
                }
                if free(parent) < SPARE {
                    return Err("cloud.no_local".into());
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            t.end()?;
        }
        let new = tmp.join(name);
        let now = look(&new)?;
        let total = now.size();
        verify(file, &new, &now, away.plain, cancelled, |n| step("check", n, total))?;
        clean::rename_new(&new, to)
    })();
    let _ = clean::erase(&tmp.to_string_lossy());
    result
}
