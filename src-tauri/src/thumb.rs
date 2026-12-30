//! Миниатюры: их делает сама macOS и хранит у себя, поэтому второй раз файл не читается.
use block2::RcBlock;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep};
use objc2_core_foundation::CGSize;
use objc2_foundation::{NSDataBase64EncodingOptions, NSDictionary, NSError, NSString, NSURL};
use objc2_quick_look_thumbnailing::{
    QLThumbnailGenerationRequest, QLThumbnailGenerationRequestRepresentationTypes as Types, QLThumbnailGenerator, QLThumbnailRepresentation,
};
use std::os::macos::fs::MetadataExt;
use std::sync::mpsc::channel;
use std::time::Duration;

/// Файл есть только в облаке: миниатюра заставила бы macOS его скачать.
const SF_DATALESS: u32 = 0x4000_0000;

pub fn make(path: &str, side: u32) -> Option<String> {
    let m = std::fs::symlink_metadata(path).ok()?;
    if !m.is_file() || m.st_flags() & SF_DATALESS != 0 {
        return None;
    }
    let (tell, wait) = channel();
    let done = RcBlock::new(move |r: *mut QLThumbnailRepresentation, _: *mut NSError| {
        // SAFETY: представление живёт до конца вызова, картинку переводим в текст сразу.
        let _ = tell.send(unsafe { r.as_ref() }.and_then(encode));
    });
    objc2::rc::autoreleasepool(|_| {
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        let size = CGSize { width: side as f64, height: side as f64 };
        // SAFETY: размер положительный, а запрос удерживает сам генератор.
        unsafe {
            let ask = QLThumbnailGenerationRequest::initWithFileAtURL_size_scale_representationTypes(
                QLThumbnailGenerationRequest::alloc(), &url, size, 1.0, Types::Thumbnail,
            );
            QLThumbnailGenerator::sharedGenerator().generateBestRepresentationForRequest_completionHandler(&ask, &done);
        }
    });
    wait.recv_timeout(Duration::from_secs(15)).ok().flatten()
}

fn encode(r: &QLThumbnailRepresentation) -> Option<String> {
    let picture = unsafe { r.CGImage() };
    let rep: Retained<NSBitmapImageRep> = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &picture);
    // Канал прозрачности система добавляет всегда, поэтому смотрим на сами точки: JPEG в несколько раз меньше.
    let (w, h) = (rep.pixelsWide(), rep.pixelsHigh());
    let clear = (0..=8).any(|x| (0..=8).any(|y| rep.colorAtX_y(x * (w - 1) / 8, y * (h - 1) / 8).is_none_or(|c| c.alphaComponent() < 1.0)));
    let (kind, name) = if clear { (NSBitmapImageFileType::PNG, "png") } else { (NSBitmapImageFileType::JPEG, "jpeg") };
    // SAFETY: словарь свойств пустой, поэтому типы значений в нём не важны.
    let data = unsafe { rep.representationUsingType_properties(kind, &NSDictionary::new()) }?;
    Some(format!("data:image/{name};base64,{}", data.base64EncodedStringWithOptions(NSDataBase64EncodingOptions(0))))
}
