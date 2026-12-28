//! User-local offline installation and side-by-side updates. No replacement of
//! running executables and no elevated service, scheduled job or login item.
mod blocks;
mod channel;
mod delta;
use crate::{Key, Lang};
mod feed;
mod partial;
mod patch;
mod quick;
#[cfg(test)]
mod setup;
mod shell;
#[cfg(test)]
mod tests;
pub use quick::{nautilus, quick_destination};

include!("common.rs");
use std::time::{Duration, Instant};
pub fn localize_shortcut(lang: Lang) -> io::Result<()> {
    shell::register(&std::env::current_exe()?, lang)
}
pub fn installed() -> bool {
    let (Ok(base), Ok(exe)) = (root(), std::env::current_exe()) else {
        return false;
    };
    fs::read_to_string(base.join("current")).is_ok_and(|s| s == VERSION)
        && executable(&base, VERSION)
            .canonicalize()
            .is_ok_and(|path| exe.canonicalize().is_ok_and(|p| p == path))
}
enum Event {
    Checked(Option<feed::Offer>),
    Staged(Ready),
}
pub struct Updater {
    next: Instant,
    pending: Option<std::sync::mpsc::Receiver<io::Result<Event>>>,
    available: Option<feed::Offer>,
    staged: Option<Ready>,
}
impl Updater {
    fn empty() -> Self {
        Self {
            next: Instant::now(),
            pending: None,
            available: None,
            staged: None,
        }
    }
    pub fn new() -> Option<Self> {
        #[cfg(feature = "preview")]
        if std::env::var_os("EFRAME_SCREENSHOT_TO").is_some()
            && std::env::var_os("ZIP_OFFER_PREVIEW").is_some()
        {
            let mut preview = Self::empty();
            preview.available = Some(feed::Offer::preview());
            preview.next = Instant::now() + Duration::from_secs(3600);
            return Some(preview);
        }
        (installed() && cfg!(any(target_arch = "x86_64", target_os = "macos"))).then(Self::empty)
    }
    pub fn version(&self) -> Option<&str> {
        self.available.as_ref().map(|v| v.version.as_str())
    }
    pub fn check_now(&mut self) {
        if self.pending.is_none() {
            self.next = Instant::now();
        }
    }
    pub fn downloading(&self) -> bool {
        self.available.is_some() && self.pending.is_some()
    }
    pub fn waiting(&self) -> bool {
        self.staged.is_some()
    }
    fn request(
        &mut self,
        ctx: &eframe::egui::Context,
        job: impl FnOnce() -> io::Result<Event> + Send + 'static,
    ) {
        let (tx, rx) = std::sync::mpsc::channel();
        let wake = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job());
            wake.request_repaint();
        });
        self.pending = Some(rx);
    }
    pub fn upgrade(&mut self, ctx: &eframe::egui::Context) {
        if self.pending.is_none()
            && self.staged.is_none()
            && let Some(offer) = self.available.clone()
        {
            self.request(ctx, move || offer.download().map(Event::Staged));
        }
    }
    pub fn poll(
        &mut self,
        ctx: &eframe::egui::Context,
        idle: bool,
        lang: Lang,
        reopen: Option<&Path>,
    ) -> io::Result<bool> {
        if let Some(rx) = &self.pending {
            let result = match rx.try_recv() {
                Ok(r) => r,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(invalid()),
                Err(_) => return Ok(false),
            };
            self.pending = None;
            match result {
                Ok(Event::Checked(offer)) => {
                    self.available = offer;
                    self.upgrade(ctx);
                }
                Ok(Event::Staged(ready)) => self.staged = Some(ready),
                Err(e) => {
                    // Keep manual retry available while the automatic retry backs off.
                    self.next = Instant::now() + Duration::from_secs(900);
                    ctx.request_repaint_after(Duration::from_secs(900));
                    return Err(e);
                }
            }
        }
        if idle && let Some(ready) = self.staged.take() {
            if let Err(e) = ready.launch(lang, reopen) {
                self.next = Instant::now() + Duration::from_secs(900);
                ctx.request_repaint_after(Duration::from_secs(900));
                return Err(e);
            }
            if let Ok(base) = root() {
                partial::discard(&base.join("delta-cache"), LIMIT as usize);
            }
            return Ok(true);
        }
        if self.pending.is_none() && self.staged.is_none() {
            let wait = self.next.saturating_duration_since(Instant::now());
            if wait.is_zero() {
                self.available = None;
                self.next = Instant::now() + Duration::from_secs(3600);
                self.request(ctx, || feed::fetch(VERSION).map(Event::Checked));
            } else {
                ctx.request_repaint_after(wait);
            }
        }
        Ok(false)
    }
}
