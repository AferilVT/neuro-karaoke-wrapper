//! macOS: `neurokaraoke://` links (the Discord sign-in callback) arrive as an Apple Event sent to
//! the running app, not as a new launch with the link as its argument. The bundle's Info.plist
//! declares the scheme; this receives the events.
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{class, define_class, msg_send, sel, AllocAnyThread};
use std::cell::RefCell;
use std::ffi::{c_char, CStr};

/// 'GURL': both the event class (kInternetEventClass) and the event id (kAEGetURL).
const GURL: u32 = u32::from_be_bytes(*b"GURL");
/// '----': keyDirectObject, the link itself.
const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");

thread_local! {
    // Apple Events are handled on the main thread.
    static ON_LINK: RefCell<Option<Box<dyn Fn(String)>>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "NKLinkHandler"]
    struct LinkHandler;

    impl LinkHandler {
        #[unsafe(method(handleGetURL:withReplyEvent:))]
        fn handle_get_url(&self, event: &AnyObject, _reply: &AnyObject) {
            let Some(url) = link_of(event) else { return };
            ON_LINK.with(|f| {
                if let Some(f) = f.borrow().as_ref() {
                    f(url);
                }
            });
        }
    }
);

fn link_of(event: &AnyObject) -> Option<String> {
    // SAFETY: `event` is the NSAppleEventDescriptor AppKit passes to the handler; both methods
    // exist on it and return autoreleased objects (or nil).
    unsafe {
        let param: Option<Retained<AnyObject>> = msg_send![event, paramDescriptorForKeyword: DIRECT_OBJECT];
        let text: Option<Retained<AnyObject>> = msg_send![&*param?, stringValue];
        let utf8: *const c_char = msg_send![&*text?, UTF8String];
        if utf8.is_null() {
            return None;
        }
        Some(CStr::from_ptr(utf8).to_string_lossy().into_owned())
    }
}

/// Calls `on_link` with every link macOS opens in this app. Call on the main thread once the
/// event loop runs (AppKit sets up its own handlers while launching).
pub fn listen_for_links(on_link: impl Fn(String) + 'static) {
    ON_LINK.with(|f| *f.borrow_mut() = Some(Box::new(on_link)));
    // SAFETY: plain NSObject subclass init; the selector matches the method defined above.
    unsafe {
        let handler: Retained<LinkHandler> = msg_send![LinkHandler::alloc(), init];
        let manager: Retained<AnyObject> = msg_send![class!(NSAppleEventManager), sharedAppleEventManager];
        let _: () = msg_send![
            &manager,
            setEventHandler: &*handler,
            andSelector: sel!(handleGetURL:withReplyEvent:),
            forEventClass: GURL,
            andEventID: GURL
        ];
        // The manager doesn't keep the handler alive: it lives as long as the app.
        std::mem::forget(handler);
    }
}

/// Links only reach an app started from its bundle (LaunchServices reads the scheme from it).
pub fn in_app_bundle(exe: &std::path::Path) -> bool {
    exe.to_string_lossy().contains(".app/Contents/MacOS/")
}
