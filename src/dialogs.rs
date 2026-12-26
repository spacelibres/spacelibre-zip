use crate::{
    Action, App, Draft, bytes,
    i18n::{Key::*, Lang},
    ui::{Icon, icon},
    vi::{Palette, bold},
};
use eframe::egui::*;
use std::sync::atomic::Ordering::Relaxed;

fn dialog(id: &str, c: Palette) -> Modal {
    Modal::new(Id::unique(id))
        .frame(Frame::new().fill(c.card).corner_radius(16).inner_margin(24))
        .backdrop_color(c.deep.gamma_multiply(0.36))
}
fn heading(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).font(bold(21.)));
    ui.add_space(8.);
}
fn primary(c: Palette, s: &str) -> Button<'_> {
    Button::new(RichText::new(s).color(c.card).font(bold(15.)))
        .fill(c.button())
        .corner_radius(7)
        .min_size(vec2(108., 36.))
}
impl App {
    pub fn dialogs(&mut self, ctx: &Context) {
        let c = self.c();
        let lang = self.settings.lang;
        let t = |k| lang.t(k);
        if let Some(job) = &self.job {
            let progress = &job.progress;
            let result = dialog("progress", c).show(ctx, |ui| {
                ui.set_width(400.);
                heading(ui, t(Busy));
                let total = progress.total.load(Relaxed);
                let done = progress.bytes.load(Relaxed);
                if total == 0 {
                    ui.spinner();
                } else {
                    ui.add(
                        ProgressBar::new(done as f32 / total as f32)
                            .fill(c.main)
                            .show_percentage(),
                    );
                    ui.monospace(format!("{} / {}", bytes(done), bytes(total)));
                }
                ui.add_space(8.);
                ui.button(t(Cancel)).clicked()
            });
            if result.inner || result.should_close() {
                progress.cancel.store(true, Relaxed)
            }
        } else if let Some(error) = &self.error {
            let result = dialog("error", c).show(ctx, |ui| {
                ui.set_width(440.);
                heading(ui, t(Failed));
                ScrollArea::vertical().max_height(245.).show(ui, |ui| {
                    ui.colored_label(c.danger, lang.error(error));
                });
                ui.add_space(8.);
                ui.add(primary(c, t(Ok))).clicked()
            });
            if result.inner || result.should_close() {
                self.error = None
            }
        } else if self.ask.is_some() {
            let mut submit = false;
            let result = dialog("password", c).show(ctx, |ui| {
                ui.set_width(380.);
                heading(ui, t(Password));
                let entry = ui.add(
                    TextEdit::singleline(&mut self.password)
                        .password(true)
                        .desired_width(380.)
                        .margin(8),
                );
                entry.request_focus();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    submit = !self.password.is_empty() && ctx.input(|i| i.key_pressed(Key::Enter));
                    submit |= ui
                        .add_enabled(!self.password.is_empty(), primary(c, t(Ok)))
                        .clicked();
                    if ui.button(t(Cancel)).clicked() {
                        ui.close()
                    }
                });
            });
            if submit {
                let action = self.ask.take().unwrap();
                self.start(action)
            } else if result.should_close() {
                self.password.clear();
                self.ask = None;
            }
        } else if let Some(draft) = &mut self.draft {
            let result = dialog("create", c).show(ctx, |ui| draft.form(ui, c, lang));
            if result.inner {
                let base = draft.paths[0]
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy();
                let picker = rfd::FileDialog::new()
                    .set_title(t(Save))
                    .add_filter("ZIP", &["zip"])
                    .set_file_name(format!("{base}.zip"));
                if let Some(mut path) = picker.save_file() {
                    if !path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
                    {
                        path.as_mut_os_string().push(".zip")
                    }
                    if path.exists() {
                        self.error = Some(crate::Error::Exists)
                    } else {
                        let d = self.draft.take().unwrap();
                        self.start(Action::Create(d, path))
                    }
                }
            } else if result.should_close() {
                self.draft = None
            }
        }
    }
}
impl Draft {
    fn form(&mut self, ui: &mut Ui, c: Palette, lang: Lang) -> bool {
        let t = |k| lang.t(k);
        ui.set_width(540.);
        heading(ui, t(Create));
        ui.horizontal(|ui| {
            if ui.button(t(Files)).clicked()
                && let Some(paths) = rfd::FileDialog::new().pick_files()
            {
                self.add(paths)
            }
            if ui.button(t(AddFolder)).clicked()
                && let Some(path) = rfd::FileDialog::new().pick_folder()
            {
                self.add(vec![path])
            }
            ui.label(format!("{} {}", self.paths.len(), t(Items)));
        });
        Frame::new()
            .fill(c.surface)
            .inner_margin(8)
            .corner_radius(8)
            .show(ui, |ui| {
                ui.set_width(524.);
                if self.paths.is_empty() {
                    let (r, _) = ui.allocate_exact_size(vec2(524., 110.), Sense::hover());
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        t(Drop),
                        FontId::proportional(15.),
                        c.muted,
                    );
                } else {
                    let mut remove = None;
                    ScrollArea::vertical()
                        .max_height(120.)
                        .min_scrolled_height(110.)
                        .show(ui, |ui| {
                            ui.set_min_height(110.);
                            for (i, path) in self.paths.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    let (r, resp) =
                                        ui.allocate_exact_size(vec2(24., 24.), Sense::click());
                                    icon(ui, r.center(), Icon::Close, c.muted);
                                    if resp.clicked() {
                                        remove = Some(i)
                                    }
                                    ui.add(Label::new(path.display().to_string()).truncate());
                                });
                            }
                        });
                    if let Some(i) = remove {
                        self.paths.remove(i);
                    }
                }
            });
        ui.horizontal(|ui| {
            ui.label(t(Level));
            for (i, k) in [Store, Fast, Standard, Best].into_iter().enumerate() {
                ui.selectable_value(&mut self.level, i, t(k));
            }
        });
        ui.checkbox(&mut self.encrypt, format!("{}  ·  AES-256", t(Encrypt)));
        if self.encrypt {
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.password)
                        .password(true)
                        .hint_text(t(Password))
                        .margin(8)
                        .desired_width(245.),
                );
                ui.add(
                    TextEdit::singleline(&mut self.confirm)
                        .password(true)
                        .hint_text(t(Confirm))
                        .margin(8)
                        .desired_width(245.),
                );
            });
        }
        ui.add_space(8.);
        let valid = !self.paths.is_empty()
            && (!self.encrypt || (!self.password.is_empty() && self.password == self.confirm));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let save = ui.add_enabled(valid, primary(c, t(Save))).clicked();
            if ui.button(t(Cancel)).clicked() {
                ui.close()
            }
            save
        })
        .inner
    }
}
