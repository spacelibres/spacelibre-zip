use super::{Device, Progress, Result, Source, confirm, eligible, platform};
use crate::{
    Key, Lang, bytes,
    vi::{Palette, bold},
};
use eframe::egui::*;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::Ordering::Relaxed,
        mpsc::{self, Receiver, TryRecvError},
    },
    time::Duration,
};

pub struct Text {
    pub write: &'static str,
    pub hybrid: &'static str,
    pub data: &'static str,
    warning: &'static str,
    empty: &'static str,
    type_id: &'static str,
    verify: &'static str,
    done: &'static str,
}
impl Text {
    #[cfg(test)]
    pub fn all(&self) -> [&'static str; 8] {
        [
            self.write,
            self.hybrid,
            self.data,
            self.warning,
            self.empty,
            self.type_id,
            self.verify,
            self.done,
        ]
    }
    pub fn new(lang: Lang) -> Self {
        let mut fields = if let Some(line) = lang.global() {
            let mut fields = line.split('\t');
            fields.nth(Key::ALL.len() - 1);
            fields
        } else {
            include_str!("messages.txt")
                .lines()
                .find_map(|s| {
                    let (code, rest) = s.split_once('|')?;
                    (code == lang.code()).then(|| rest.split('|'))
                })
                .expect("USB translation")
        };
        let mut next = || fields.next().expect("USB field");
        Self {
            write: next(),
            hybrid: next(),
            data: next(),
            warning: next(),
            empty: next(),
            type_id: next(),
            verify: next(),
            done: next(),
        }
    }
}

type Scan = Result<(Source, Vec<Device>)>;
enum State {
    Scanning(Receiver<Scan>),
    Select(Source, Vec<Device>),
    Writing(Arc<Progress>, Receiver<Result<()>>),
    Finished(Result<()>),
}

pub struct Picker {
    path: PathBuf,
    selected: Option<usize>,
    typed: String,
    accepted: bool,
    state: State,
}
impl Picker {
    pub fn new(path: PathBuf) -> Self {
        let (tx, rx) = mpsc::channel();
        let image = path.clone();
        std::thread::spawn(move || {
            let result = Source::open(&image).and_then(|s| {
                let mut devices = platform::list()?;
                devices.retain(|d| eligible(d, s.len));
                Ok((s, devices))
            });
            let _ = tx.send(result);
        });
        Self {
            path,
            selected: None,
            typed: String::new(),
            accepted: false,
            state: State::Scanning(rx),
        }
    }
    fn receive(&mut self) {
        match &self.state {
            State::Scanning(rx) => match rx.try_recv() {
                Ok(Ok((s, list))) => self.state = State::Select(s, list),
                Ok(Err(e)) => self.state = State::Finished(Err(e)),
                Err(TryRecvError::Disconnected) => {
                    self.state = State::Finished(Err(super::Error::Changed))
                }
                _ => {}
            },
            State::Writing(_, rx) => match rx.try_recv() {
                Ok(r) => self.state = State::Finished(r),
                Err(TryRecvError::Disconnected) => {
                    self.state = State::Finished(Err(super::Error::Changed))
                }
                _ => {}
            },
            _ => {}
        }
    }
    fn begin(&mut self) {
        let Some(i) = self.selected else { return };
        let State::Select(source, devices) = &self.state else {
            return;
        };
        let Some(device) = devices.get(i).cloned() else {
            return;
        };
        if !self.accepted || !confirm(&device, &self.typed, source.len) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let p = Arc::new(Progress::default());
        let State::Select(source, _) =
            std::mem::replace(&mut self.state, State::Writing(p.clone(), rx))
        else {
            unreachable!()
        };
        let typed = std::mem::take(&mut self.typed);
        std::thread::spawn(move || {
            let _ = tx.send(super::write(source, device, &typed, &p));
        });
    }
    /// Return true only after dismissal. Never allow Escape, close, or the
    /// automatic updater to tear down an in-flight write.
    pub fn show(&mut self, ctx: &Context, c: Palette, lang: Lang) -> bool {
        self.receive();
        let t = |k| lang.t(k);
        let m = Text::new(lang);
        let mut close = false;
        let mut begin = false;
        let mut refresh = false;
        let id = Id::unique("usb");
        let dialog = Modal::new(id)
            .area(Modal::default_area(id).fade_in(false))
            .frame(Frame::new().fill(c.card).corner_radius(16).inner_margin(24))
            .backdrop_color(c.deep.gamma_multiply(0.36))
            .show(ctx, |ui| {
                ui.set_width(532.);
                ui.label(RichText::new(m.write).font(bold(22.)));
                ui.add(Label::new(self.path.to_string_lossy().as_ref()).truncate());
                ui.add_space(8.);
                match &self.state {
                    State::Scanning(_) => {
                        ctx.request_repaint_after(Duration::from_millis(100));
                        ui.spinner();
                        close = ui.button(t(Key::Cancel)).clicked();
                    }
                    State::Select(source, devices) => {
                        ui.horizontal(|ui| {
                            ui.strong(format!("ISO · {}", bytes(source.len)));
                            ui.separator();
                            refresh = ui.button("↻ USB").clicked();
                        });
                        ui.add_space(8.);
                        if devices.is_empty() {
                            ui.label(m.empty);
                        }
                        ScrollArea::vertical().max_height(105.).show(ui, |ui| {
                            for (i, d) in devices.iter().enumerate() {
                                let name =
                                    format!("{}  ·  {}  ·  {}", d.id, bytes(d.size), d.model);
                                if ui
                                    .selectable_label(self.selected == Some(i), name)
                                    .clicked()
                                {
                                    self.selected = Some(i);
                                    self.typed.clear();
                                    self.accepted = false;
                                }
                            }
                        });
                        let mut allowed = false;
                        if let Some(d) = self.selected.and_then(|i| devices.get(i)) {
                            ui.add_space(8.);
                            ui.checkbox(
                                &mut self.accepted,
                                RichText::new(m.warning).color(c.danger).strong(),
                            );
                            ui.horizontal_wrapped(|ui| {
                                ui.label(m.type_id);
                                ui.monospace(&d.id);
                                ui.add(
                                    TextEdit::singleline(&mut self.typed)
                                        .desired_width(106.)
                                        .char_limit(24),
                                );
                            });
                            allowed = self.accepted && confirm(d, &self.typed, source.len);
                        }
                        ui.add_space(12.);
                        ui.horizontal(|ui| {
                            close = ui.button(t(Key::Cancel)).clicked();
                            begin = ui
                                .add_enabled(
                                    allowed,
                                    Button::new(RichText::new(m.write).color(c.card).strong())
                                        .fill(c.danger)
                                        .min_size(vec2(132., 36.)),
                                )
                                .clicked();
                        });
                    }
                    State::Writing(p, _) => {
                        ctx.request_repaint_after(Duration::from_millis(100));
                        let total = p.total.load(Relaxed);
                        let done = p.bytes.load(Relaxed);
                        if total == 0 {
                            ui.spinner();
                        } else {
                            ui.strong(if done < total / 2 { m.write } else { m.verify });
                            ui.add(
                                ProgressBar::new(done as f32 / total as f32)
                                    .show_percentage()
                                    .fill(c.main),
                            );
                        }
                        ui.colored_label(c.warning, m.warning);
                        if ui
                            .add_enabled(!p.cancel.load(Relaxed), Button::new(t(Key::Cancel)))
                            .clicked()
                        {
                            p.cancel.store(true, Relaxed);
                        }
                    }
                    State::Finished(result) => {
                        match result {
                            Ok(()) => {
                                ui.colored_label(c.success, m.done);
                            }
                            Err(e) => {
                                ui.colored_label(c.danger, lang.error(e));
                            }
                        }
                        close = ui.button(t(Key::Ok)).clicked();
                    }
                }
            });
        if begin {
            self.begin();
            ctx.request_repaint()
        }
        if matches!(self.state, State::Writing(..)) {
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose)
            }
            return false;
        }
        if refresh {
            *self = Self::new(self.path.clone());
            ctx.request_repaint()
        }
        close || dialog.should_close()
    }
}
#[test]
fn complete_warnings() {
    for &lang in Lang::ALL {
        let m = Text::new(lang);
        for s in [
            m.write, m.hybrid, m.data, m.warning, m.empty, m.type_id, m.verify, m.done,
        ] {
            assert!(!s.trim().is_empty())
        }
    }
}

#[test]
fn confirm_dialog_keeps_warning_visible() {
    let ctx = Context::default();
    crate::vi::fonts(&ctx, Lang::En);
    let palette = crate::vi::themes()[0];
    palette.style(&ctx);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(780., 560.));
    let source = Source {
        file: tempfile::tempfile().unwrap(),
        len: 2048,
        modified: std::time::SystemTime::now(),
    };
    let device = Device {
        id: "test".into(),
        model: "Example".into(),
        identity: "sample".into(),
        size: 4096,
    };
    let mut picker = Picker {
        path: "test.iso".into(),
        selected: Some(0),
        accepted: false,
        typed: String::new(),
        state: State::Select(source, vec![device; 5]),
    };
    for &lang in Lang::ALL {
        let m = Text::new(lang);
        for frame in 0..4 {
            let output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    ui.disable();
                    assert!(!picker.show(ui.ctx(), palette, lang));
                },
            );
            if frame == 3 {
                for expected in [m.warning, m.type_id, m.write] {
                    assert!(output.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t)
                        if t.galley.text() == expected && screen.contains_rect(t.visual_bounding_rect())
                            && !t.galley.elided)), "{lang:?}: {expected}");
                }
            }
        }
    }
}
