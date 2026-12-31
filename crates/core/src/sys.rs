//! Тонкие обёртки над системными вызовами macOS.
use std::ffi::CString;
use std::io;
use std::path::Path;

pub const VREG: u32 = 1;
pub const VDIR: u32 = 2;

const ATTR_CMN_NAME: u32 = 0x0000_0001;
const ATTR_CMN_OBJTYPE: u32 = 0x0000_0008;
const ATTR_CMN_MODTIME: u32 = 0x0000_0400;
const ATTR_CMN_FILEID: u32 = 0x0200_0000;
const ATTR_CMN_ERROR: u32 = 0x2000_0000;
const ATTR_CMN_RETURNED_ATTRS: u32 = 0x8000_0000;
const ATTR_DIR_MOUNTSTATUS: u32 = 0x0000_0004;
const ATTR_FILE_LINKCOUNT: u32 = 0x0000_0001;
const ATTR_FILE_ALLOCSIZE: u32 = 0x0000_0004;
// Расширенные атрибуты передаются в поле fork при FSOPT_ATTR_CMN_EXTENDED.
const ATTR_CMNEXT_CLONEID: u32 = 0x0000_0100;
const ATTR_CMNEXT_CLONE_REFCNT: u32 = 0x0000_1000;
const FSOPT_NOFOLLOW: u64 = 1;
const FSOPT_ATTR_CMN_EXTENDED: u64 = 0x20;
/// Отличает идентификатор клона от номера inode.
pub const CLONE: u64 = 1 << 63;

#[repr(C)]
struct AttrList {
    bitmapcount: u16,
    reserved: u16,
    common: u32,
    vol: u32,
    dir: u32,
    file: u32,
    fork: u32,
}

unsafe extern "C" {
    fn getattrlistbulk(
        dirfd: libc::c_int,
        alist: *const AttrList,
        buf: *mut libc::c_void,
        size: libc::size_t,
        options: u64,
    ) -> libc::c_int;
    fn getattrlist(
        path: *const libc::c_char,
        alist: *const AttrList,
        buf: *mut libc::c_void,
        size: libc::size_t,
        options: u32,
    ) -> libc::c_int;
    fn fsgetpath(
        buf: *mut libc::c_char,
        size: libc::size_t,
        fsid: *const libc::fsid_t,
        id: u64,
    ) -> libc::ssize_t;
    fn getiopolicy_np(iotype: libc::c_int, scope: libc::c_int) -> libc::c_int;
    fn setiopolicy_np(iotype: libc::c_int, scope: libc::c_int, policy: libc::c_int) -> libc::c_int;
}

pub struct RawEntry<'a> {
    pub name: &'a str,
    pub kind: u32,
    pub mtime: u32,
    pub ino: u64,
    pub alloc: u64,
    /// Общие данные: одинаковый ключ у жёстких ссылок и у клонов APFS одного файла.
    pub shared: Option<u64>,
    pub mountpoint: bool,
}

/// Буфер для getattrlistbulk, выровненный по 8 байт. Один на поток.
pub struct DirBuf(Vec<u64>);
impl Default for DirBuf {
    fn default() -> Self {
        DirBuf(vec![0; 32 * 1024 / 8])
    }
}

struct Fd(libc::c_int);
impl Drop for Fd {
    fn drop(&mut self) {
        unsafe { libc::close(self.0) };
    }
}

/// Читает каталог вместе с метаданными: один системный вызов на сотни файлов.
pub fn read_dir_bulk(
    path: &str,
    buf: &mut DirBuf,
    mut each: impl FnMut(RawEntry<'_>),
) -> io::Result<()> {
    let c = CString::new(path).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
    let raw = unsafe { libc::open(c.as_ptr(), flags) };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    let fd = Fd(raw);
    let list = AttrList {
        bitmapcount: 5,
        reserved: 0,
        common: ATTR_CMN_RETURNED_ATTRS
            | ATTR_CMN_NAME
            | ATTR_CMN_ERROR
            | ATTR_CMN_OBJTYPE
            | ATTR_CMN_MODTIME
            | ATTR_CMN_FILEID,
        vol: 0,
        dir: ATTR_DIR_MOUNTSTATUS,
        file: ATTR_FILE_LINKCOUNT | ATTR_FILE_ALLOCSIZE,
        fork: ATTR_CMNEXT_CLONEID | ATTR_CMNEXT_CLONE_REFCNT,
    };
    let options = FSOPT_NOFOLLOW | FSOPT_ATTR_CMN_EXTENDED;
    let bytes = buf.0.len() * 8;
    loop {
        let n = unsafe {
            getattrlistbulk(fd.0, &list, buf.0.as_mut_ptr().cast(), bytes, options)
        };
        if n < 0 {
            let e = io::Error::last_os_error();
            match e.raw_os_error() {
                Some(libc::EINTR) => continue,
                // Известная причуда APFS: ERANGE вместо 0 после точно заполненного буфера.
                Some(libc::ERANGE) => return Ok(()),
                _ => return Err(e),
            }
        }
        if n == 0 {
            return Ok(());
        }
        let all: &[u8] = &bytemuck::cast_slice(&buf.0)[..bytes];
        let mut off = 0usize;
        for _ in 0..n {
            let len = u32_at(all, off) as usize;
            if len < 24 || off + len > all.len() {
                return Err(io::Error::from(io::ErrorKind::InvalidData));
            }
            if let Some(e) = parse(&all[off..off + len]) {
                each(e);
            }
            off += len;
        }
    }
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_ne_bytes(b[o..o + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], o: usize) -> u64 {
    u64::from_ne_bytes(b[o..o + 8].try_into().unwrap())
}

fn parse(r: &[u8]) -> Option<RawEntry<'_>> {
    let (common, dir, file, ext) = (u32_at(r, 4), u32_at(r, 12), u32_at(r, 16), u32_at(r, 20));
    let mut p = 24;
    if common & ATTR_CMN_ERROR != 0 {
        if u32_at(r, p) != 0 {
            return None;
        }
        p += 4;
    }
    if common & ATTR_CMN_NAME == 0 {
        return None;
    }
    let start = p + u32_at(r, p) as i32 as usize;
    let len = u32_at(r, p + 4) as usize;
    let name = std::str::from_utf8(r.get(start..start + len.checked_sub(1)?)?).ok()?;
    p += 8;
    let mut e =
        RawEntry { name, kind: 0, mtime: 0, ino: 0, alloc: 0, shared: None, mountpoint: false };
    if common & ATTR_CMN_OBJTYPE != 0 {
        e.kind = u32_at(r, p);
        p += 4;
    }
    if common & ATTR_CMN_MODTIME != 0 {
        e.mtime = (u64_at(r, p) as i64).clamp(0, u32::MAX as i64) as u32;
        p += 16;
    }
    if common & ATTR_CMN_FILEID != 0 {
        e.ino = u64_at(r, p);
        p += 8;
    }
    if dir & ATTR_DIR_MOUNTSTATUS != 0 {
        e.mountpoint = u32_at(r, p) & 1 != 0;
        p += 4;
    }
    if file & ATTR_FILE_LINKCOUNT != 0 {
        if u32_at(r, p) > 1 {
            e.shared = Some(e.ino);
        }
        p += 4;
    }
    if file & ATTR_FILE_ALLOCSIZE != 0 {
        e.alloc = u64_at(r, p);
        p += 8;
    }
    if e.kind == VREG && ext & ATTR_CMNEXT_CLONEID != 0 {
        let id = u64_at(r, p);
        p += 8;
        if ext & ATTR_CMNEXT_CLONE_REFCNT != 0 && u32_at(r, p) > 1 && e.shared.is_none() {
            e.shared = Some(id | CLONE);
        }
    }
    Some(e)
}

/// Запрещает процессу скачивать файлы из iCloud, когда мы просто смотрим на каталоги.
pub fn never_download_cloud_files() {
    unsafe { setiopolicy_np(3, 0, 1) };
}

const DISK: libc::c_int = 0;
const PROCESS: libc::c_int = 0;
const UTILITY: libc::c_int = 4;

/// Сколько дел сейчас ждёт человек и уступает ли программа диск, когда таких дел нет.
static HURRY: std::sync::Mutex<(usize, bool)> = std::sync::Mutex::new((0, false));

fn pace(f: impl FnOnce(&mut (usize, bool))) {
    let mut h = HURRY.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut h);
    unsafe { setiopolicy_np(DISK, PROCESS, if h.0 == 0 && h.1 { UTILITY } else { 0 }) };
}

/// Фоновая работа уступает диск остальным программам.
pub fn yield_disk(on: bool) {
    pace(|h| h.1 = on);
}

/// Человек сам запустил это и ждёт: пока жив хотя бы один такой знак, диск работает на полной скорости.
pub struct Hurry(());
impl Hurry {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Hurry {
        pace(|h| h.0 += 1);
        Hurry(())
    }
}
impl Drop for Hurry {
    fn drop(&mut self) {
        pace(|h| h.0 -= 1);
    }
}

/// Уступает ли диск вся программа прямо сейчас.
pub fn yielding() -> bool {
    unsafe { getiopolicy_np(DISK, PROCESS) == UTILITY }
}

#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub struct DiskSpace {
    pub total: u64,
    pub free: u64,
    pub used: u64,
}

pub fn disk_space(path: &str) -> io::Result<DiskSpace> {
    let c = CString::new(path)?;
    let mut s: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(c.as_ptr(), &mut s) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let b = s.f_bsize as u64;
    let (total, free) = (s.f_blocks * b, s.f_bavail * b);
    Ok(DiskSpace { total, free, used: total.saturating_sub(free) })
}

/// Сколько занимает сам том. На диске APFS рядом с ним лежат система, Preboot, Recovery и подкачка,
/// и все они делят одно свободное место.
pub fn volume_used(mount: &str) -> Option<u64> {
    const ATTR_VOL_SPACEUSED: u32 = 0x0080_0000;
    const ATTR_VOL_INFO: u32 = 0x8000_0000;
    let c = CString::new(mount).ok()?;
    let list = AttrList {
        bitmapcount: 5,
        reserved: 0,
        common: 0,
        vol: ATTR_VOL_INFO | ATTR_VOL_SPACEUSED,
        dir: 0,
        file: 0,
        fork: 0,
    };
    let mut buf = [0u8; 12];
    let r = unsafe { getattrlist(c.as_ptr(), &list, buf.as_mut_ptr().cast(), buf.len(), 0) };
    (r == 0 && u32_at(&buf, 0) == 12).then(|| u64_at(&buf, 4))
}

/// Где лежит файл с таким номером на томе `root`. Клоны APFS помнят номер файла, с которого сняты.
pub fn path_of(root: &str, ino: u64) -> Option<String> {
    let c = CString::new(root).ok()?;
    let mut s: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    let mut buf = [0u8; 4096];
    let n = unsafe { fsgetpath(buf.as_mut_ptr().cast(), buf.len(), &s.f_fsid, ino) };
    let end = buf.iter().position(|b| *b == 0)?;
    (n > 0).then(|| String::from_utf8(buf[..end].to_vec()).ok())?
}

/// Тома, которые делят место с диском данных: имя для показа и занятое место.
pub fn neighbours(mount: &str) -> Vec<(&'static str, u64)> {
    // disk3s1s1 и disk3s1 — один том: первый это его запечатанный снимок.
    let volume = |dev: &str| {
        let d = dev.trim_start_matches("/dev/disk");
        let mut p = d.split('s');
        Some((p.next()?.to_string(), p.next()?.to_string()))
    };
    let mut raw: *mut libc::statfs = std::ptr::null_mut();
    let n = unsafe { libc::getmntinfo(&mut raw, libc::MNT_NOWAIT) };
    if n <= 0 || raw.is_null() {
        return vec![];
    }
    let text = |c: &[libc::c_char]| unsafe { std::ffi::CStr::from_ptr(c.as_ptr()) }.to_string_lossy().into_owned();
    let all: Vec<(String, String)> = unsafe { std::slice::from_raw_parts(raw, n as usize) }
        .iter()
        .map(|m| (text(&m.f_mntfromname), text(&m.f_mntonname)))
        .collect();
    let Some(me) = all.iter().find(|m| m.1 == mount).and_then(|m| volume(&m.0)) else { return vec![] };
    let mut seen = std::collections::HashSet::from([me.1.clone()]);
    let mut out = Vec::new();
    for (dev, at) in &all {
        let Some((disk, part)) = volume(dev) else { continue };
        if disk != me.0 || !seen.insert(part) {
            continue;
        }
        let name = match at.rsplit('/').next().unwrap_or("") {
            "" | "mnt1" => "macos",
            "VM" => "swap",
            "Preboot" => "boot",
            "Update" => "update",
            "Recovery" => "recovery",
            _ => continue,
        };
        out.extend(volume_used(at).map(|b| (name, b)));
    }
    out.sort_by_key(|x| std::cmp::Reverse(x.1));
    out
}

/// Сколько macOS готова освободить сама: копии из облака, старые снимки, загруженные обновления.
pub fn purgeable(path: &str) -> u64 {
    use objc2_foundation::{NSArray, NSNumber, NSString, NSURL, NSURLVolumeAvailableCapacityForImportantUsageKey as KEY};
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    let key = unsafe { KEY };
    let all = url
        .resourceValuesForKeys_error(&NSArray::from_slice(&[key]))
        .ok()
        .and_then(|v| v.objectForKey(key))
        .and_then(|v| v.downcast::<NSNumber>().ok())
        .map_or(0, |n| n.unsignedLongLongValue());
    all.saturating_sub(disk_space(path).map_or(u64::MAX, |d| d.free))
}

/// Полный доступ к диску есть, если читается база TCC. Запросов у пользователя это не вызывает.
/// Пробуем открыть файлы, которые macOS показывает только с полным доступом. Содержимое не читаем.
/// Одного файла мало: в macOS 27.3 личной базы TCC уже нет, а Safari или Сообщениями могли не пользоваться.
pub fn has_full_disk_access(home: &str) -> bool {
    opens_any(&[
        Path::new("/Library/Application Support/com.apple.TCC/TCC.db").into(),
        Path::new("/Library/Preferences/com.apple.TimeMachine.plist").into(),
        Path::new(home).join("Library/Application Support/com.apple.TCC/TCC.db"),
        Path::new(home).join("Library/Safari/Bookmarks.plist"),
        Path::new(home).join("Library/Safari/History.db"),
        Path::new(home).join("Library/Messages/chat.db"),
    ])
}

fn opens_any(files: &[std::path::PathBuf]) -> bool {
    files.iter().any(|f| std::fs::File::open(f).is_ok())
}

/// Каталоги, чтение которых без полного доступа вызывает системные запросы или отказ.
pub fn protected_dirs(home: &str) -> Vec<String> {
    [
        "Desktop",
        "Documents",
        "Downloads",
        "Pictures",
        "Movies",
        "Music",
        ".Trash",
        "Library/Containers",
        "Library/Group Containers",
        "Library/Daemon Containers",
        "Library/Mobile Documents",
        "Library/CloudStorage",
        "Library/Mail",
        "Library/Messages",
        "Library/Safari",
        "Library/Calendars",
        "Library/Reminders",
        "Library/HomeKit",
        "Library/Photos",
        "Library/Application Support/AddressBook",
        "Library/Application Support/CallHistoryDB",
        "Library/Application Support/MobileSync",
        "Library/Application Support/com.apple.TCC",
    ]
    .iter()
    .map(|p| format!("{home}/{p}"))
    .collect()
}

/// Кто чем занят: открытый файл, сама запущенная программа или её рабочая папка.
#[derive(Debug, Clone)]
pub struct User {
    pub path: String,
    pub name: String,
    pub cwd: bool,
}

const PROC_PIDLISTFDS: libc::c_int = 1;
const FD_VNODE: u32 = 1;
const PROC_PIDFDVNODEPATHINFO: libc::c_int = 2;
#[repr(C)]
#[derive(Clone, Copy)]
struct FdInfo {
    fd: i32,
    kind: u32,
}
#[repr(C)]
struct FdPath {
    file: [u64; 3],
    at: libc::vnode_info_path,
}
unsafe extern "C" {
    fn proc_pidfdinfo(pid: libc::c_int, fd: libc::c_int, flavor: libc::c_int, buf: *mut libc::c_void, size: libc::c_int) -> libc::c_int;
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]).into_owned()
}
fn path_in(v: &libc::vnode_info_path) -> String {
    text(unsafe { std::slice::from_raw_parts((&raw const v.vip_path).cast::<u8>(), libc::PATH_MAX as usize) })
}

/// Запущенные программы: номер, путь и имя, понятное человеку.
fn programs() -> Vec<(i32, String, String)> {
    let mut pids = vec![0i32; 8192];
    let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), (pids.len() * 4) as i32) }.max(0);
    pids.truncate(n as usize);
    pids.into_iter()
        .filter(|p| *p > 0 && *p != std::process::id() as i32)
        .map(|pid| {
            let mut b = vec![0u8; 4096];
            unsafe { libc::proc_pidpath(pid, b.as_mut_ptr().cast(), b.len() as u32) };
            let exe = text(&b);
            let name = exe.rsplit('/').next().unwrap_or("").to_string();
            // Claude Code запускается из файла, названного номером версии.
            let name = if exe.contains("/claude/versions/") || exe.contains("/claude-code/") { "Claude Code".into() } else { name };
            (pid, exe, name)
        })
        .collect()
}

fn cwd(pid: i32) -> Option<String> {
    unsafe {
        let mut i: libc::proc_vnodepathinfo = std::mem::zeroed();
        let size = size_of_val(&i) as i32;
        if libc::proc_pidinfo(pid, libc::PROC_PIDVNODEPATHINFO, 0, (&raw mut i).cast(), size) != size {
            return None;
        }
        Some(path_in(&i.pvi_cdir)).filter(|p| p.len() > 1)
    }
}

fn shell(name: &str) -> bool {
    matches!(name, "zsh" | "bash" | "fish" | "sh" | "login" | "tmux" | "git" | "")
}

/// Рабочие папки запущенных программ: путь и имя. Оболочки не считаем, они ничего не делают сами.
pub fn working_dirs() -> Vec<(String, String)> {
    programs().into_iter().filter(|p| !shell(&p.2)).filter_map(|p| Some((cwd(p.0)?, p.2))).collect()
}

/// Всё, что программы этого человека держат открытым. Чужие процессы macOS не показывает.
pub fn open_files() -> Vec<User> {
    let mut out = Vec::new();
    for (pid, exe, name) in programs() {
        // Поиск и предпросмотр macOS заглядывают в файлы на мгновение и сами их отпускают.
        if ["mdworker", "mds", "mdbulkimport", "QuickLook", "com.apple.quicklook"].iter().any(|p| name.starts_with(p)) {
            continue;
        }
        if !shell(&name) && let Some(path) = cwd(pid) {
            out.push(User { path, name: name.clone(), cwd: true });
        }
        let one = size_of::<FdInfo>();
        let need = unsafe { libc::proc_pidinfo(pid, PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) }.max(0) as usize;
        let mut fds = vec![FdInfo { fd: 0, kind: 0 }; need / one + 32];
        let got = unsafe { libc::proc_pidinfo(pid, PROC_PIDLISTFDS, 0, fds.as_mut_ptr().cast(), (fds.len() * one) as i32) };
        fds.truncate(got.max(0) as usize / one);
        for f in fds.into_iter().filter(|f| f.kind == FD_VNODE) {
            unsafe {
                let mut i: FdPath = std::mem::zeroed();
                let size = size_of::<FdPath>() as i32;
                if proc_pidfdinfo(pid, f.fd, PROC_PIDFDVNODEPATHINFO, (&raw mut i).cast(), size) == size {
                    out.push(User { path: path_in(&i.at), name: name.clone(), cwd: false });
                }
            }
        }
        out.push(User { path: exe, name, cwd: false });
    }
    // Корень данных macOS виден под двумя именами, у нас везде короткое.
    out.iter_mut().for_each(|u| {
        if u.path.starts_with(crate::tree::DATA_VOLUME) {
            u.path = crate::tree::user_path(&u.path).to_string();
        }
    });
    out.retain(|u| u.path.len() > 1);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_open_file_is_enough_for_access() {
        let f = std::env::temp_dir().join(format!("safer-open-{}", std::process::id()));
        let gone = f.with_extension("gone");
        std::fs::write(&f, "").unwrap();
        assert!(opens_any(&[gone.clone(), f.clone()]));
        assert!(!opens_any(&[gone]));
        std::fs::remove_file(f).unwrap();
    }
}

#[repr(C)]
struct SearchBlock {
    returnattrs: *const AttrList,
    returnbuffer: *mut u8,
    returnbuffersize: usize,
    maxmatches: libc::c_ulong,
    timelimit: libc::timeval,
    searchparams1: *const u8,
    sizeofsearchparams1: usize,
    searchparams2: *const u8,
    sizeofsearchparams2: usize,
    searchattrs: AttrList,
}
unsafe extern "C" {
    fn searchfs(path: *const libc::c_char, block: *mut SearchBlock, matches: *mut libc::c_ulong, script: u32, options: u32, state: *mut u8) -> libc::c_int;
}

/// Все файлы тома, в имени которых есть `part`: поиск ведёт сама файловая система.
/// `hit` получает полный путь и отвечает, продолжать ли. `stop` проверяется и тогда, когда ничего не находится.
pub fn find_names(mount: &str, part: &str, mut hit: impl FnMut(String) -> bool, stop: &impl Fn() -> bool) -> io::Result<()> {
    const ATTR_CMN_FSID: u32 = 4;
    const ATTR_CMN_OBJID: u32 = 0x20;
    const START: u32 = 1;
    const PARTIAL: u32 = 2;
    const FILES: u32 = 8;
    let list = |common| AttrList { bitmapcount: 5, reserved: 0, common, vol: 0, dir: 0, file: 0, fork: 0 };
    let c = CString::new(mount)?;
    // Длина, ссылка на имя (смещение от самой ссылки и длина) и само имя с нулём на конце.
    let mut want = vec![0u8; 12];
    want.extend_from_slice(part.as_bytes());
    want.push(0);
    want.resize(want.len().next_multiple_of(4), 0);
    let all = want.len() as u32;
    want[0..4].copy_from_slice(&all.to_ne_bytes());
    want[4..8].copy_from_slice(&8i32.to_ne_bytes());
    want[8..12].copy_from_slice(&(part.len() as u32 + 1).to_ne_bytes());
    let give = list(ATTR_CMN_FSID | ATTR_CMN_OBJID);
    let mut found = vec![0u8; 64 * 1024];
    let mut state = [0u8; 556];
    let mut block = SearchBlock {
        returnattrs: &give,
        returnbuffer: found.as_mut_ptr(),
        returnbuffersize: found.len(),
        maxmatches: 1000,
        // Короткими шагами, чтобы поиск можно было остановить.
        timelimit: libc::timeval { tv_sec: 0, tv_usec: 300_000 },
        searchparams1: want.as_ptr(),
        sizeofsearchparams1: want.len(),
        searchparams2: want.as_ptr(),
        sizeofsearchparams2: want.len(),
        searchattrs: list(ATTR_CMN_NAME),
    };
    let mut options = START | PARTIAL | FILES;
    let mut again = 0;
    loop {
        let mut n: libc::c_ulong = 0;
        // SAFETY: все указатели живут до конца вызова, размеры переданы вместе с ними.
        let r = unsafe { searchfs(c.as_ptr(), &mut block, &mut n, 0x0800_0103, options, state.as_mut_ptr()) };
        let err = io::Error::last_os_error().raw_os_error().unwrap_or(0);
        options &= !START;
        if r != 0 && err == libc::EBUSY && again < 5 {
            // Каталог изменился, пока мы искали: начинаем сначала, повторы отсеет тот, кто спрашивал.
            again += 1;
            options |= START;
            continue;
        }
        if r != 0 && err != libc::EAGAIN {
            return Err(io::Error::from_raw_os_error(err));
        }
        let mut at = 0;
        for _ in 0..n {
            if at + 20 > found.len() {
                break;
            }
            let len = u32_at(&found, at) as usize;
            // SAFETY: fsid_t это два i32, буфер проверен на длину.
            let fsid: libc::fsid_t = unsafe { std::ptr::read_unaligned(found[at + 4..].as_ptr().cast()) };
            let id = u64_at(&found, at + 12);
            at += len.max(20);
            let mut buf = [0u8; 4096];
            let got = unsafe { fsgetpath(buf.as_mut_ptr().cast(), buf.len(), &fsid, id) };
            let end = buf.iter().position(|b| *b == 0).unwrap_or(0);
            let Some(path) = (got > 0).then(|| String::from_utf8(buf[..end].to_vec()).ok()).flatten() else { continue };
            if !hit(path) {
                return Ok(());
            }
        }
        if r == 0 || stop() {
            return Ok(());
        }
    }
}
