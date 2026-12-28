//! Finder sends local documents as kAEOpenDocuments events instead of argv.
use objc2::{define_class, msg_send, rc::Retained, runtime::AnyObject, sel};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager, NSObject};
use std::{cell::RefCell, path::PathBuf};

thread_local! {
    static PENDING: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
    static CONTEXT: RefCell<Option<eframe::egui::Context>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "SpaceLibreZipDocuments"]
    struct Documents;
    impl Documents {
        #[unsafe(method(handleDocuments:withReplyEvent:))]
        fn receive(&self, event: &NSAppleEventDescriptor, _reply: *mut AnyObject) {
            // AEKeyword is a four-byte OSType. kDirectObject is a list of file URLs.
            let list: Option<Retained<NSAppleEventDescriptor>> = unsafe {
                msg_send![event, paramDescriptorForKeyword: u32::from_be_bytes(*b"----")]
            };
            let Some(list) = list else {return};
            for i in 1..=list.numberOfItems().min(1024) {
                let Some(item) = list.descriptorAtIndex(i) else { continue };
                let Some(url) = item.fileURLValue().filter(|url| url.isFileURL()) else {continue};
                if let Some(s) = url.path() {
                    let path = PathBuf::from(s.to_string());
                    if path.is_absolute() && path.is_file() {
                        PENDING.with_borrow_mut(|queue| queue.push(path));
                    }
                }
            }
            CONTEXT.with_borrow(|slot| if let Some(ctx) = slot { ctx.request_repaint() });
        }
    }
);

pub fn listen() -> impl Drop {
    use objc2::AnyThread;
    // Keep this object alive for the entire native run loop, including cold launch.
    let handler: Retained<Documents> = unsafe { msg_send![Documents::alloc(), init] };
    let manager = NSAppleEventManager::sharedAppleEventManager();
    unsafe {
        let _: () = msg_send![&manager, setEventHandler: &*handler,
            andSelector: sel!(handleDocuments:withReplyEvent:),
            forEventClass: u32::from_be_bytes(*b"aevt"),
            andEventID: u32::from_be_bytes(*b"odoc")];
    }
    handler
}

pub fn take(ctx: &eframe::egui::Context) -> Vec<PathBuf> {
    CONTEXT.with_borrow_mut(|slot| {
        slot.get_or_insert_with(|| ctx.clone());
    });
    PENDING.with_borrow_mut(std::mem::take)
}
