//! Быстрый просмотр: та же панель, которую Finder открывает по пробелу.
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, NSObject, Sel};
use objc2::{AnyThread, DefinedClass, define_class, msg_send, sel};
use objc2_foundation::{NSInteger, NSString, NSURL};
use std::cell::{OnceCell, RefCell};
use tauri::{AppHandle, Manager};

#[link(name = "Quartz", kind = "framework")]
unsafe extern "C" {}

#[derive(Default)]
pub struct Shown {
    url: RefCell<Option<Retained<NSURL>>>,
}

define_class!(
    // SAFETY: NSObject ничего не требует от наследников, Drop не реализован.
    #[unsafe(super(NSObject))]
    #[name = "CullPreviewSource"]
    #[ivars = Shown]
    struct Source;

    impl Source {
        #[unsafe(method(numberOfPreviewItemsInPreviewPanel:))]
        fn count(&self, _panel: *mut AnyObject) -> NSInteger {
            self.ivars().url.borrow().is_some() as NSInteger
        }
        #[unsafe(method(previewPanel:previewItemAtIndex:))]
        fn item(&self, _panel: *mut AnyObject, _index: NSInteger) -> *mut NSURL {
            // Адрес живёт в источнике, а источник живёт до конца программы.
            self.ivars().url.borrow().as_ref().map_or(std::ptr::null_mut(), |u| Retained::as_ptr(u).cast_mut())
        }
    }
);

thread_local! {
    static SOURCE: OnceCell<Retained<Source>> = const { OnceCell::new() };
}
fn source<T>(f: impl FnOnce(&Source) -> T) -> T {
    SOURCE.with(|s| {
        f(s.get_or_init(|| {
            let this = Source::alloc().set_ivars(Shown::default());
            // SAFETY: обычная инициализация NSObject.
            unsafe { msg_send![super(this), init] }
        }))
    })
}

extern "C-unwind" fn accepts(_: *mut AnyObject, _: Sel, _: *mut AnyObject) -> Bool {
    Bool::YES
}
extern "C-unwind" fn begin(_: *mut AnyObject, _: Sel, panel: *mut AnyObject) {
    // SAFETY: панель передаёт сама система, источник переживёт её.
    source(|s| unsafe { msg_send![panel, setDataSource: s] })
}
extern "C-unwind" fn end(_: *mut AnyObject, _: Sel, _: *mut AnyObject) {}

/// Панель ищет хозяина среди окон программы, поэтому окно учим отвечать ей.
unsafe fn teach(window: *mut AnyObject) {
    unsafe {
        let class = objc2::ffi::object_getClass(window).cast_mut();
        let add = |s: Sel, f: Imp, types: &std::ffi::CStr| {
            // Если метод уже есть, система просто ответит отказом.
            objc2::ffi::class_addMethod(class, s, f, types.as_ptr());
        };
        add(sel!(acceptsPreviewPanelControl:), std::mem::transmute::<extern "C-unwind" fn(_, _, _) -> _, Imp>(accepts), c"B@:@");
        add(sel!(beginPreviewPanelControl:), std::mem::transmute::<extern "C-unwind" fn(_, _, _), Imp>(begin), c"v@:@");
        add(sel!(endPreviewPanelControl:), std::mem::transmute::<extern "C-unwind" fn(_, _, _), Imp>(end), c"v@:@");
    }
}

/// Открывает просмотр, а если он уже открыт на этом же файле, закрывает.
pub fn toggle(app: &AppHandle, path: String) {
    let a = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(window) = a.get_webview_window("main").and_then(|w| w.ns_window().ok()) else { return };
        let Some(class) = AnyClass::get(c"QLPreviewPanel") else { return };
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path));
        // SAFETY: главный поток, а подписи методов взяты из QLPreviewPanel.h.
        unsafe {
            teach(window.cast());
            let panel: *mut AnyObject = msg_send![class, sharedPreviewPanel];
            if panel.is_null() {
                return;
            }
            let open: bool = msg_send![panel, isVisible];
            let same = source(|s| s.ivars().url.replace(Some(url.clone()))).is_some_and(|old| old.path() == url.path());
            if open && same {
                let _: () = msg_send![panel, orderOut: std::ptr::null::<AnyObject>()];
                return;
            }
            if !open {
                let _: () = msg_send![panel, makeKeyAndOrderFront: std::ptr::null::<AnyObject>()];
            }
            // Если наше окно сейчас не главное, панель хозяина не находит и осталась бы пустой.
            begin(std::ptr::null_mut(), sel!(beginPreviewPanelControl:), panel);
            let _: () = msg_send![panel, reloadData];
        }
    });
}
