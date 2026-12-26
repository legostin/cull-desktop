//! Системные уведомления. Работают только из собранного .app.
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, define_class, msg_send};
use objc2_foundation::{NSBundle, NSError, NSString};
use objc2_user_notifications::*;
use std::sync::OnceLock;

static CLICK: OnceLock<Box<dyn Fn(&str) + Send + Sync>> = OnceLock::new();

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "SpaceSaferNotifications"]
    struct Delegate;
    unsafe impl NSObjectProtocol for Delegate {}
    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn present(
            &self,
            _c: &UNUserNotificationCenter,
            _n: &UNNotification,
            done: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List,));
        }
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn clicked(
            &self,
            _c: &UNUserNotificationCenter,
            r: &UNNotificationResponse,
            done: &block2::DynBlock<dyn Fn()>,
        ) {
            if let Some(f) = CLICK.get() {
                f(&r.notification().request().identifier().to_string());
            }
            done.call(());
        }
    }
);

fn center() -> Option<Retained<UNUserNotificationCenter>> {
    // Вне .app этот вызов роняет процесс.
    let bundled = std::env::current_exe().ok()?.to_string_lossy().contains(".app/Contents/MacOS/");
    (bundled && NSBundle::mainBundle().bundleIdentifier().is_some())
        .then(UNUserNotificationCenter::currentNotificationCenter)
}

/// Вызывается один раз на главном потоке.
pub fn setup(on_click: impl Fn(&str) + Send + Sync + 'static) {
    let _ = CLICK.set(Box::new(on_click));
    let Some(c) = center() else { return };
    let d: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(), init] };
    c.setDelegate(Some(ProtocolObject::from_ref(&*d)));
    std::mem::forget(d); // центр хранит слабую ссылку, а нужен делегат до конца работы
}

pub fn ask_permission() {
    if let Some(c) = center() {
        let done = RcBlock::new(|_ok: Bool, _e: *mut NSError| {});
        c.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert, &done);
    }
}

pub fn show(id: &str, title: &str, body: &str) {
    let Some(c) = center() else {
        eprintln!("уведомление: {title}: {body}");
        return;
    };
    let n = UNMutableNotificationContent::new();
    n.setTitle(&NSString::from_str(title));
    n.setBody(&NSString::from_str(body));
    let r = UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(id), &n, None);
    let done = RcBlock::new(|e: *mut NSError| {
        if let Some(e) = unsafe { e.as_ref() } {
            eprintln!("уведомление не показано: {}", e.localizedDescription());
        }
    });
    c.addNotificationRequest_withCompletionHandler(&r, Some(&done));
}
