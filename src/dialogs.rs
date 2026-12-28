use crate::archive::{FORMATS, Kind};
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
        } else if self.show_formats {
            let result = dialog("formats", c).show(ctx, |ui| {
                ui.set_width(584.);
                heading(ui, t(Formats));
                format_grid(ui, c, lang, None, &mut self.format_query);
                ui.add_space(6.);
                ui.horizontal_wrapped(|ui| {
                    let close = ui.add(primary(c, t(Ok))).clicked();
                    #[cfg(windows)]
                    if self.updater.is_some()
                        && ui.button(lang.shell_labels()[0]).clicked()
                        && let Err(e) = crate::delivery::default_apps()
                    {
                        self.error = Some(e.into());
                        return true;
                    }
                    close
                })
                .inner
            });
            if result.inner || result.should_close() {
                self.show_formats = false;
                self.format_query.clear();
            }
        } else if let Some(draft) = &mut self.draft {
            if draft.choosing {
                let result = dialog("choose", c).show(ctx, |ui| {
                    ui.set_width(584.);
                    heading(ui, t(Choose));
                    let choice =
                        format_grid(ui, c, lang, Some(draft.format), &mut self.format_query);
                    ui.add_space(6.);
                    if ui.button(t(Cancel)).clicked() {
                        ui.close()
                    }
                    choice
                });
                if let Some(i) = result.inner {
                    draft.format = i;
                    if !FORMATS[i].password() {
                        draft.encrypt = false;
                        draft.password.clear();
                        draft.confirm.clear();
                    }
                    draft.choosing = false;
                } else if result.should_close() {
                    draft.choosing = false;
                }
                if !draft.choosing {
                    self.format_query.clear();
                }
                return;
            }
            let result = dialog("create", c).show(ctx, |ui| draft.form(ui, c, lang));
            if result.inner {
                let fmt = FORMATS[draft.format].standard_dsk(draft.standard_dsk);
                let input = &draft.paths[0];
                let base = if fmt.single() || input.is_dir() {
                    input.file_name()
                } else {
                    input.file_stem()
                }
                .unwrap_or_default()
                .to_string_lossy();
                let picker = rfd::FileDialog::new()
                    .set_title(t(Save))
                    .add_filter(fmt.label, &[fmt.suffix])
                    .set_file_name(format!("{base}.{}", fmt.suffix));
                if let Some(mut path) = picker.save_file() {
                    if !fmt.matches(&path) {
                        path.as_mut_os_string().push(format!(".{}", fmt.suffix))
                    }
                    if crate::archive::format(&path) != Some(fmt) {
                        self.error = Some(crate::Error::Unsupported)
                    } else if path.exists() {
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
        let fmt = FORMATS[self.format].standard_dsk(self.standard_dsk);
        ScrollArea::vertical()
            .id_salt("archive-options")
            .max_height((ui.ctx().content_rect().height() - 176.).max(160.))
            .show(ui, |ui| self.options(ui, c, lang, fmt));
        ui.add_space(8.);
        let mut valid = !self.paths.is_empty()
            && (!self.encrypt || (!self.password.is_empty() && self.password == self.confirm));
        if valid && fmt.single() && (self.paths.len() != 1 || !self.paths[0].is_file()) {
            valid = false;
        }
        if valid && fmt.flat() && self.paths.iter().any(|p| p.is_dir()) {
            valid = false;
            ui.colored_label(c.warning, t(Flat));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let save = ui.add_enabled(valid, primary(c, t(Save))).clicked();
            if ui.button(t(Cancel)).clicked() {
                ui.close()
            }
            save
        })
        .inner
    }
    fn options(&mut self, ui: &mut Ui, c: Palette, lang: Lang, fmt: crate::archive::Format) {
        let t = |k| lang.t(k);
        ui.set_width(540.);
        ui.horizontal_wrapped(|ui| {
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
        let list_height = if self.encrypt { 78. } else { 110. };
        Frame::new()
            .fill(c.surface)
            .inner_margin(8)
            .corner_radius(8)
            .show(ui, |ui| {
                ui.set_width(524.);
                if self.paths.is_empty() {
                    let (r, _) = ui.allocate_exact_size(vec2(524., list_height), Sense::hover());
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
                        .max_height(list_height + 10.)
                        .min_scrolled_height(list_height)
                        .show(ui, |ui| {
                            ui.set_min_height(list_height);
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
        ui.horizontal_wrapped(|ui| {
            ui.label(t(Type));
            let title = format!("{}    .{}       ", fmt.label, fmt.suffix);
            let button = ui.add(
                Button::new(RichText::new(title).font(bold(15.)).color(c.button()))
                    .fill(c.tint())
                    .min_size(vec2(218., 34.)),
            );
            let center = button.rect.right_center() - vec2(16., 0.);
            ui.painter().add(Shape::line(
                vec![
                    center + vec2(-4., -2.),
                    center + vec2(0., 2.),
                    center + vec2(4., -2.),
                ],
                Stroke::new(1.7, c.button()),
            ));
            if button.clicked() {
                self.choosing = true;
            }
            if fmt.single() {
                ui.label(t(Single));
            }
            if fmt.kind == Kind::Arj {
                ui.label(t(Store));
            }
        });
        if fmt.kind == Kind::Arj {
            ui.label(t(Latin));
        }
        if fmt.kind == Kind::Lzx {
            ui.label(t(AmigaLzx));
        }
        if fmt.kind == Kind::Ha {
            ui.checkbox(&mut self.ha_hsc, t(ForceHsc));
            ui.label(t(if self.ha_hsc { HscHint } else { HaHint }));
        }
        if fmt.kind == Kind::Cram {
            ui.label(t(CramLimit));
        }
        if fmt.kind == Kind::Pna {
            ui.checkbox(&mut self.solid_pna, t(SolidPna))
                .on_hover_text(t(SolidHint));
        }
        if matches!(fmt.kind, Kind::Sit | Kind::MacBinary | Kind::BinHex) {
            ui.label(t(MacName));
        }
        if matches!(fmt.kind, Kind::MacBinary | Kind::BinHex) {
            ui.label(t(MacForkHint));
        }
        if fmt.kind == Kind::Cpt {
            ui.checkbox(&mut self.cpt_resource_forks, t(CptPair));
            ui.label(t(CptHint));
            if self.cpt_resource_forks {
                ui.label(t(CptPairHint));
            }
        }
        if fmt.kind == Kind::Rpm {
            ui.label(t(RpmData));
        }
        if matches!(fmt.kind, Kind::AppleSingle | Kind::AppleDouble) {
            ui.label(t(AppleForkHint));
        }
        if fmt.kind == Kind::Ace {
            ui.label(t(AceHint));
        }
        if fmt.kind == Kind::Dms {
            ui.label(t(DmsDisk));
        }
        if matches!(fmt.kind, Kind::Adf | Kind::Hdf) {
            ui.label(t(AmigaDisk));
        }
        if fmt.kind == Kind::Lynx {
            ui.label(t(CbmLynx));
        }
        if fmt.kind == Kind::D64 {
            ui.label(t(CbmDisk));
        }
        if fmt.kind == Kind::T64 {
            ui.label(t(Tape));
        }
        if fmt.kind == Kind::Uc2 {
            ui.label(t(Uc2Hint));
        }
        if fmt.kind == Kind::Sqz {
            ui.label(t(SqzHint));
        }
        if fmt.kind == Kind::Hyp {
            ui.label(t(HypHint));
        }
        if fmt.kind == Kind::Ice {
            ui.label(t(IceHint));
        }
        if fmt.kind == Kind::PackIce {
            ui.label(t(PackIceHint));
        }
        if matches!(fmt.kind, Kind::Arc | Kind::Zoo | Kind::Sq) {
            ui.label(t(DosName));
        }
        if fmt.kind == Kind::Atr {
            use crate::archive::AtrLayout;
            ui.horizontal_wrapped(|ui| {
                ui.label(t(DiskLayout));
                for (layout, label) in [
                    (AtrLayout::Auto, t(AtrAuto)),
                    (AtrLayout::Dos20s, "DOS 2.0S"),
                    (AtrLayout::Dos25, "DOS 2.5"),
                    (AtrLayout::Dos20d, "DOS 2.0D"),
                ] {
                    ui.selectable_value(&mut self.atr_layout, layout, label);
                }
            });
            ui.label(t(AtrHint));
        }
        if fmt.kind == Kind::Edsk {
            ui.horizontal(|ui| {
                ui.label(t(DiskLayout));
                ui.selectable_value(&mut self.standard_dsk, false, "EDSK");
                ui.selectable_value(&mut self.standard_dsk, true, "DSK");
            });
        }
        if fmt.kind == Kind::Zpaq {
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.journal, t(Journal));
                if self.journal {
                    if ui.button(t(Previous)).clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter("ZPAQ", &["zpaq"])
                            .pick_file()
                    {
                        self.previous = Some(path);
                    }
                    if let Some(path) = &self.previous {
                        ui.add(
                            Label::new(path.file_name().unwrap_or_default().to_string_lossy())
                                .truncate(),
                        )
                        .on_hover_text(path.display().to_string());
                    }
                }
            });
            if self.journal && self.previous.is_some() {
                ui.label(t(SnapshotHint));
            }
            if !self.journal {
                self.previous = None
            }
        }
        if fmt.levels() && !(fmt.kind == Kind::Ha && self.ha_hsc) {
            ui.horizontal_wrapped(|ui| {
                ui.label(t(Level));
                let last = if fmt.kind == Kind::Td0 {
                    AdvancedTd
                } else {
                    Best
                };
                for (i, k) in [Store, Fast, Standard, last].into_iter().enumerate() {
                    let label = if i == 3 && fmt.codec == Some("gzip") {
                        "Zopfli"
                    } else {
                        t(k)
                    };
                    ui.selectable_value(&mut self.level, i, label);
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            let swm = fmt.kind == Kind::Swm;
            if fmt.kind == Kind::Zpaq && self.journal {
                if self.previous.is_some() && ui.button(t(ClearBase)).clicked() {
                    self.previous = None;
                }
                return;
            }
            if swm {
                ui.label(t(Split));
            } else {
                ui.checkbox(&mut self.split, t(Split));
            }
            if swm || self.split {
                if self.volume_mib == 0 {
                    self.volume_mib = 100;
                }
                ui.add(
                    DragValue::new(&mut self.volume_mib)
                        .range(1..=65536)
                        .suffix(" MiB"),
                )
                .on_hover_text(t(PartSize));
                ComboBox::from_id_salt("volume")
                    .selected_text(t(Size))
                    .width(88.)
                    .show_ui(ui, |ui| {
                        for size in [1, 10, 50, 100, 500, 700, 1024, 2048, 4095, 8192] {
                            ui.selectable_value(&mut self.volume_mib, size, format!("{size} MiB"));
                        }
                    });
                match fmt.kind {
                    Kind::Zip => {
                        ui.selectable_value(&mut self.zip_layout, 0, ".001");
                        ui.selectable_value(&mut self.zip_layout, 1, ".z01")
                            .on_hover_text(t(Classic));
                        ui.selectable_value(&mut self.zip_layout, 2, "ZIP64")
                            .on_hover_text(t(Force64));
                    }
                    Kind::Pna => {
                        ui.selectable_value(&mut self.native_pna, false, ".pna.001");
                        ui.selectable_value(&mut self.native_pna, true, ".part1.pna");
                    }
                    Kind::Swm => {
                        ui.weak(".swm · 2.swm");
                    }
                    Kind::Rar => {
                        ui.weak(".part01.rar");
                    }
                    _ => {
                        ui.weak(format!(".{}.001", fmt.suffix));
                    }
                }
            }
        });
        if fmt.kind == Kind::Swm {
            ui.weak(t(SwmLimit));
        }
        if fmt.password() {
            ui.checkbox(&mut self.encrypt, format!("{}  ·  AES-256", t(Encrypt)));
        }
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
    }
}
#[test]
fn localized_controls_fit_small_window() {
    let ctx = Context::default();
    crate::vi::fonts(&ctx, Lang::En);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(780., 560.));
    let mut draft = Draft {
        format: FORMATS.iter().position(|f| f.kind == Kind::Cpt).unwrap(),
        cpt_resource_forks: true,
        split: true,
        paths: vec!["Docs".into()],
        ..Default::default()
    };
    for c in crate::vi::themes() {
        c.style(&ctx);
        for &lang in Lang::ALL {
            for kind in [
                Kind::Cpt,
                Kind::Zip,
                Kind::Pna,
                Kind::Zpaq,
                Kind::Atr,
                Kind::Swm,
            ] {
                draft.format = FORMATS.iter().position(|f| f.kind == kind).unwrap();
                draft.encrypt = kind == Kind::Zip;
                draft.journal = kind == Kind::Zpaq;
                draft.previous = draft.journal.then(|| "base.zpaq".into());
                let mut area = Rect::NOTHING;
                // Let egui settle the modal size after each change of language.
                for _ in 0..3 {
                    let _ = ctx.run_ui(
                        RawInput {
                            screen_rect: Some(screen),
                            ..Default::default()
                        },
                        |ui| {
                            area = dialog("create", c)
                                .show(ui.ctx(), |ui| draft.form(ui, c, lang))
                                .response
                                .rect;
                        },
                    );
                }
                assert!(
                    area.is_positive() && screen.contains_rect(area),
                    "{lang:?} {kind:?}: {area:?}"
                );
            }
        }
    }
}

fn format_grid(
    ui: &mut Ui,
    c: Palette,
    lang: Lang,
    current: Option<usize>,
    query: &mut String,
) -> Option<usize> {
    let mut chosen = None;
    let group = |f: &crate::archive::Format| match (f.kind, f.codec) {
        _ if !f.writable() => 4,
        _ if f.single() => 3,
        (Kind::Tar, Some(_)) => 1,
        (Kind::Cpio, Some(_)) => 2,
        _ => 0,
    };
    ui.add(
        TextEdit::singleline(query)
            .desired_width(562.)
            .margin(8)
            .hint_text(lang.t(FindFormat)),
    );
    let needle = query.trim().trim_start_matches('.').to_ascii_lowercase();
    let alias = current
        .is_none()
        .then(|| crate::archive::format(std::path::Path::new(&format!("sample.{needle}"))))
        .flatten();
    ScrollArea::vertical()
        .max_height(307.)
        .min_scrolled_height(307.)
        .show(ui, |ui| {
            ui.set_min_height(307.);
            let mut found = false;
            for (id, title) in [
                lang.t(Multi),
                "TAR +",
                "CPIO +",
                lang.t(Streams),
                lang.t(ReadOnly),
            ]
            .iter()
            .enumerate()
            {
                if id == 4 && current.is_some() {
                    continue;
                }
                let formats: Vec<_> = FORMATS
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| {
                        group(f) == id
                            && (needle.is_empty()
                                || Some(**f) == alias
                                || f.label.to_ascii_lowercase().contains(&needle)
                                || f.suffix.to_ascii_lowercase().contains(&needle))
                    })
                    .collect();
                if formats.is_empty() {
                    continue;
                }
                found = true;
                ui.label(
                    RichText::new(format!("{title}    {}", formats.len()))
                        .font(bold(15.))
                        .color(c.muted),
                );
                for chunk in formats.chunks(4) {
                    ui.horizontal(|ui| {
                        for &(i, f) in chunk {
                            let text = if id == 1 || id == 2 {
                                format!(".{}", f.suffix)
                            } else {
                                f.label.to_owned()
                            };
                            let on = current == Some(i);
                            let rect = vec2(136., 32.);
                            let fill = if on { c.button() } else { c.surface };
                            let fg = if on { c.card } else { c.ink };
                            let btn = Button::new(RichText::new(text).color(fg))
                                .fill(fill)
                                .stroke(Stroke::NONE)
                                .corner_radius(6)
                                .sense(if current.is_some() {
                                    Sense::click()
                                } else {
                                    Sense::hover()
                                });
                            if ui
                                .add_sized(rect, btn)
                                .on_hover_text(if f.kind == Kind::DosJar {
                                    lang.t(DosJarHint).to_owned()
                                } else {
                                    format!("{}    .{}", f.label, f.suffix)
                                })
                                .clicked()
                            {
                                chosen = Some(i);
                            }
                        }
                    });
                }
                ui.add_space(5.);
            }
            if !found {
                ui.label(lang.t(Nothing));
            }
        });
    chosen
}
