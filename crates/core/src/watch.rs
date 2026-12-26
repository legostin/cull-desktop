//! FSEvents: система сама сообщает, какие каталоги изменились, в том числе пока приложение было закрыто.
use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::mpsc::Sender;

type Ref = *mut c_void;

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn FSEventsGetCurrentEventId() -> u64;
    fn FSEventStreamCreate(
        alloc: Ref,
        cb: extern "C" fn(Ref, *mut c_void, usize, *mut c_void, *const u32, *const u64),
        ctx: *const Context,
        paths: Ref,
        since: u64,
        latency: f64,
        flags: u32,
    ) -> Ref;
    fn FSEventStreamSetDispatchQueue(s: Ref, q: Ref);
    fn FSEventStreamStart(s: Ref) -> u8;
    fn FSEventStreamStop(s: Ref);
    fn FSEventStreamInvalidate(s: Ref);
    fn FSEventStreamRelease(s: Ref);
    fn CFStringCreateWithCString(a: Ref, s: *const c_char, enc: u32) -> Ref;
    fn CFArrayCreate(a: Ref, v: *const Ref, n: isize, cb: *const c_void) -> Ref;
    fn CFRelease(r: Ref);
    static kCFTypeArrayCallBacks: c_void;
    fn dispatch_queue_create(label: *const c_char, attr: Ref) -> Ref;
    fn dispatch_sync_f(q: Ref, ctx: *mut c_void, f: extern "C" fn(*mut c_void));
}

#[repr(C)]
struct Context {
    version: isize,
    info: *mut c_void,
    retain: *const c_void,
    release: *const c_void,
    describe: *const c_void,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Изменилось содержимое каталога.
    Dir(String, u64),
    /// Система потеряла подробности: каталог надо перечитать целиком.
    Subtree(String, u64),
}

pub fn current_event_id() -> u64 {
    unsafe { FSEventsGetCurrentEventId() }
}

pub struct Watcher {
    stream: Ref,
    queue: Ref,
    info: *mut Sender<Change>,
}
unsafe impl Send for Watcher {}
unsafe impl Sync for Watcher {}

extern "C" fn callback(
    _: Ref,
    info: *mut c_void,
    n: usize,
    paths: *mut c_void,
    flags: *const u32,
    ids: *const u64,
) {
    const LOST: u32 = 0x1 | 0x2 | 0x4 | 0x8 | 0x20; // MustScan, UserDropped, KernelDropped, Wrapped, RootChanged
    const HISTORY_DONE: u32 = 0x10;
    let tx = unsafe { &*(info as *const Sender<Change>) };
    let paths = paths as *const *const c_char;
    for i in 0..n {
        let (path, flag, id) =
            unsafe { (CStr::from_ptr(*paths.add(i)), *flags.add(i), *ids.add(i)) };
        if flag & HISTORY_DONE != 0 {
            continue;
        }
        let Ok(p) = path.to_str() else { continue };
        let p = if p.len() > 1 { p.trim_end_matches('/') } else { p }.to_string();
        let _ = tx.send(if flag & LOST != 0 { Change::Subtree(p, id) } else { Change::Dir(p, id) });
    }
}

impl Watcher {
    pub fn start(path: &str, since: u64, latency: f64, tx: Sender<Change>) -> Option<Watcher> {
        const UTF8: u32 = 0x0800_0100;
        let c = CString::new(path).ok()?;
        let info = Box::into_raw(Box::new(tx));
        unsafe {
            let s = CFStringCreateWithCString(std::ptr::null_mut(), c.as_ptr(), UTF8);
            let arr = CFArrayCreate(std::ptr::null_mut(), &s, 1, &raw const kCFTypeArrayCallBacks);
            let ctx = Context {
                version: 0,
                info: info.cast(),
                retain: std::ptr::null(),
                release: std::ptr::null(),
                describe: std::ptr::null(),
            };
            let stream =
                FSEventStreamCreate(std::ptr::null_mut(), callback, &ctx, arr, since, latency, 0);
            CFRelease(arr);
            CFRelease(s);
            if stream.is_null() {
                drop(Box::from_raw(info));
                return None;
            }
            let queue =
                dispatch_queue_create(c"space-safer.fsevents".as_ptr(), std::ptr::null_mut());
            FSEventStreamSetDispatchQueue(stream, queue);
            let w = Watcher { stream, queue, info };
            (FSEventStreamStart(stream) != 0).then_some(w)
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        extern "C" fn nop(_: *mut c_void) {}
        unsafe {
            FSEventStreamStop(self.stream);
            FSEventStreamInvalidate(self.stream);
            // Дожидаемся вызовов, которые уже выполняются, и только потом освобождаем канал.
            dispatch_sync_f(self.queue, std::ptr::null_mut(), nop);
            FSEventStreamRelease(self.stream);
            drop(Box::from_raw(self.info));
        }
    }
}
