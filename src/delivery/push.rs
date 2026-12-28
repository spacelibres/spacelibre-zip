//! The stream is only a wake-up hint. The signed channel is still authoritative.
use super::{VERSION, feed, invalid, version};
use std::{
    io::{self, BufRead, BufReader, Read},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

const URL: &str = "https://zip.spacelibre.cn/events/releases";

pub(super) struct Subscription {
    rx: mpsc::Receiver<()>,
    stop: Arc<AtomicBool>,
    worker: thread::Thread,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.worker.unpark();
    }
}

impl Subscription {
    pub fn notified(&self) -> bool {
        self.rx.try_recv().is_ok()
    }

    pub fn start(ctx: eframe::egui::Context) -> Self {
        // One notification is enough to fetch the newest signed manifest.
        let (tx, rx) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        let handle = thread::spawn(move || {
            let notify = || {
                if tx.try_send(()).is_ok() {
                    ctx.request_repaint();
                }
            };
            let mut seen = version(VERSION).expect("package version");
            let mut initial = true;
            let mut delay = 2;
            while !cancel.load(Ordering::Acquire) {
                let mut connected = false;
                let _ = stream(|input| {
                    consume(input, &cancel, |release| {
                        connected = true;
                        if release > seen {
                            seen = release;
                            notify();
                        }
                    })
                });
                if cancel.load(Ordering::Acquire) {
                    break;
                }
                // A network that blocks streaming can still get one startup
                // recovery via the signed mirror/GitHub route. Never poll it.
                if initial && !connected {
                    notify();
                }
                initial = false;
                if connected {
                    delay = 2;
                }
                thread::park_timeout(Duration::from_secs(delay));
                delay = (delay * 2).min(300);
            }
        });
        Self {
            rx,
            stop,
            worker: handle.thread().clone(),
        }
    }
}

fn stream(read: impl FnOnce(&mut dyn BufRead) -> io::Result<()>) -> io::Result<()> {
    let response = feed::agent()
        .get(URL)
        .header("Accept", "text/event-stream")
        .header("Accept-Encoding", "identity")
        .config()
        .max_redirects(0)
        .timeout_global(None)
        .timeout_per_read(Some(Duration::from_secs(100)))
        .build()
        .call()
        .map_err(io::Error::other)?;
    if response.status() != 200
        || response
            .headers()
            .get("Content-Type")
            .and_then(|v| v.to_str().ok())
            != Some("text/event-stream")
    {
        return Err(invalid());
    }
    read(&mut BufReader::new(response.into_body().into_reader()))
}

// Strict, bounded subset of SSE. Caddy forwards blank-line terminated
// "event: release" frames and comments. No URLs or commands are accepted.
fn consume(
    input: &mut dyn BufRead,
    stop: &AtomicBool,
    mut event: impl FnMut([u32; 3]),
) -> io::Result<()> {
    let mut line = String::new();
    let mut release = false;
    let mut data = None;
    while !stop.load(Ordering::Acquire) {
        line.clear();
        (&mut *input).take(128).read_line(&mut line)?;
        if !line.ends_with('\n') {
            return Err(invalid());
        }
        let field = line.trim_end_matches(['\r', '\n']);
        if field.is_empty() {
            if let (true, Some(v)) = (release, data.take()) {
                event(v);
            }
            release = false;
        } else if field == "event: release" && !release {
            release = true;
        } else if let Some(v) = field.strip_prefix("data: ") {
            if data.replace(version(v)?).is_some() {
                return Err(invalid());
            }
        } else if !field.starts_with(':') {
            return Err(invalid());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_complete_release_frames_wake_the_updater() {
        let mut seen = vec![];
        let mut input = &b": keepalive\n\ndata: 8.0.0\n\nevent: release\r\ndata: 1.2.3\r\n\r\nevent: release\ndata: 1.2.4\n"[..];
        assert!(consume(&mut input, &AtomicBool::new(false), |v| seen.push(v)).is_err());
        assert_eq!(seen, [[1, 2, 3]]);
    }
    #[test]
    fn bad_frames_and_cancel_never_wake() {
        for data in [
            "https://example.org",
            "0.1.01",
            &"1".repeat(200),
            "1.0.0\ndata: 2.0.0",
        ] {
            let text = format!("event: release\ndata: {data}\n\n");
            assert!(consume(&mut text.as_bytes(), &AtomicBool::new(false), |_| panic!()).is_err());
        }
        consume(
            &mut &b"event: release\ndata: 1.2.3\n\n"[..],
            &AtomicBool::new(true),
            |_| panic!(),
        )
        .unwrap();
    }
    #[test]
    #[ignore = "requires the live production HTTPS event stream"]
    fn official_stream_delivers_snapshot() {
        let stop = AtomicBool::new(false);
        stream(|input| consume(input, &stop, |_| stop.store(true, Ordering::Release))).unwrap();
        assert!(stop.load(Ordering::Acquire));
    }
}
