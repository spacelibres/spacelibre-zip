use crate::{
    App, Draft, filename,
    i18n::{Key::*, Lang},
    vi::{Art, Palette, bold},
};
use eframe::egui::*;

pub fn area(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
pub fn label(ui: &Ui, r: Rect, s: impl ToString, font: FontId, color: Color32) {
    let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(r));
    let text = s.to_string();
    let mut job = eframe::egui::text::LayoutJob::simple_singleline(text, font, color);
    job.wrap.max_rows = 1;
    job.wrap.max_width = r.width().max(0.);
    job.wrap.break_anywhere = true;
    let galley = painter.layout_job(job);
    painter.galley(
        r.left_center() - vec2(0., galley.size().y / 2.),
        galley,
        color,
    );
}
pub fn image(ui: &Ui, t: &TextureHandle, r: Rect) {
    ui.painter()
        .image(t.id(), r, area(0., 0., 1., 1.), Color32::WHITE);
}
#[derive(Clone, Copy)]
pub enum Icon {
    Folder,
    Plus,
    Clock,
    Back,
    Extract,
    Test,
    File,
    Lock,
    Close,
}
pub fn icon(ui: &Ui, center: Pos2, i: Icon, color: Color32) {
    let painter = ui.painter();
    let p = |x: f32, y: f32| center + vec2(x, y);
    let pen = Stroke::new(1.7, color);
    let line = |coords: &[(i8, i8)]| {
        painter.add(Shape::line(
            coords.iter().map(|&(x, y)| p(x as f32, y as f32)).collect(),
            pen,
        ));
    };
    match i {
        Icon::Folder => {
            line(&[(-9, 6), (-9, -7), (-3, -7), (0, -4), (8, -4), (8, -1)]);
            line(&[(-9, 6), (-6, -1), (10, -1), (7, 6), (-9, 6)])
        }
        Icon::Plus => {
            line(&[(-7, 0), (7, 0)]);
            line(&[(0, -7), (0, 7)])
        }
        Icon::Clock => {
            painter.circle_stroke(center, 8., pen);
            line(&[(0, -5), (0, 0), (4, 2)])
        }
        Icon::Back => {
            line(&[(0, -7), (-7, 0), (0, 7)]);
            line(&[(-7, 0), (8, 0)])
        }
        Icon::Extract => {
            line(&[(0, -9), (0, 3)]);
            line(&[(-5, -2), (0, 3), (5, -2)]);
            line(&[(-8, 1), (-8, 8), (8, 8), (8, 1)])
        }
        Icon::Test => {
            painter.circle_stroke(center, 9., pen);
            line(&[(-5, 0), (-1, 4), (5, -3)])
        }
        Icon::File => {
            line(&[(-6, 8), (-6, -8), (2, -8), (7, -3), (7, 8), (-6, 8)]);
            line(&[(2, -8), (2, -3), (7, -3)]);
            line(&[(-3, 2), (4, 2)])
        }
        Icon::Lock => {
            painter.rect_stroke(
                Rect::from_center_size(p(0., 3.), vec2(12., 9.)),
                2,
                pen,
                StrokeKind::Inside,
            );
            line(&[(-4, -1), (-4, -6), (-2, -8), (2, -8), (4, -6), (4, -1)])
        }
        Icon::Close => {
            line(&[(-5, -5), (5, 5)]);
            line(&[(-5, 5), (5, -5)])
        }
    }
}
pub fn action(ui: &mut Ui, c: Palette, r: Rect, i: Icon, s: &str, primary: bool) -> bool {
    let resp = ui
        .interact(r, ui.scope_id().with(("action", s)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let hover = resp.hovered() || resp.has_focus();
    let bg = match (primary, hover) {
        (true, true) => c.ink,
        (true, false) => c.button(),
        (false, true) => c.tint(),
        _ => c.card,
    };
    let fg = if primary { c.card } else { c.ink };
    ui.painter().rect(
        r,
        9,
        bg,
        Stroke::new(
            1.,
            if primary {
                bg
            } else if hover {
                c.main
            } else {
                c.line
            },
        ),
        StrokeKind::Inside,
    );
    let font = bold(if r.height() > 43. { 16. } else { 14. });
    let text = ui.painter().layout_no_wrap(s.into(), font.clone(), fg);
    let x = r.center().x - (text.size().x + 30.) / 2.;
    icon(ui, pos2(x + 10., r.center().y), i, fg);
    label(
        ui,
        area(x + 30., r.top(), r.right() - x - 31., r.height()),
        s,
        font,
        fg,
    );
    resp.clicked()
}
impl App {
    pub fn screen(&mut self, ui: &mut Ui) {
        let c = self.c();
        let r = ui.max_rect();
        let pad = if r.width() < 900. { 24. } else { 40. };
        let left = r.left() + pad;
        let right = r.right() - pad;
        let p = ui.painter().clone();
        p.rect_filled(r, 0, c.surface);
        p.rect_filled(area(r.left(), r.top(), r.width(), 84.), 0, c.card);
        p.hline(r.x_range(), r.top() + 84., Stroke::new(1., c.line));
        let logo = area(left - 8., r.top() + 16., 234., 52.);
        image(ui, &self.art.logo, logo);
        if ui
            .interact(logo, ui.scope_id().with("home"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(self.t(Home))
            .clicked()
        {
            self.view = None;
            self.reset();
        }
        p.vline(
            left + 240.,
            r.top() + 29. ..=r.top() + 55.,
            Stroke::new(1., c.line),
        );
        label(
            ui,
            area(left + 258., r.top() + 16., 100., 52.),
            "ZIP",
            bold(23.),
            c.ink,
        );
        let mut h = ui.new_child(
            UiBuilder::new()
                .max_rect(area(right - 385., r.top() + 20., 385., 44.))
                .layout(Layout::right_to_left(Align::Center)),
        );
        let prev = (self.settings.theme, self.settings.lang);
        ComboBox::from_id_salt("language")
            .width(118.)
            .selected_text(self.t(Language))
            .show_ui(&mut h, |ui| {
                for lang in [Lang::Hans, Lang::Hant, Lang::En, Lang::Ja] {
                    ui.selectable_value(&mut self.settings.lang, lang, lang.t(Language));
                }
            });
        h.add_space(8.);
        for (i, theme) in self.colors.iter().enumerate().rev() {
            let (circle, response) = h.allocate_exact_size(vec2(22., 28.), Sense::click());
            if response.hovered() || i == self.settings.theme {
                p.circle_stroke(circle.center(), 11.5, Stroke::new(1.6, theme.main));
            }
            p.circle_filled(circle.center(), 8.4, theme.primary);
            if response
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(format!("{} {:02}", self.t(Theme), i + 1))
                .clicked()
            {
                self.settings.theme = i;
            }
        }
        if prev != (self.settings.theme, self.settings.lang) {
            self.settings.save();
            let next = self.c();
            next.style(ui.ctx());
            self.art = Art::new(ui.ctx(), next);
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::Icon(Some(next.icon().into())));
            ui.ctx().request_repaint();
        }
        let body = area(left, r.top() + 108., right - left, r.height() - 172.);
        if self.view.is_some() {
            self.browser(ui, body)
        } else {
            self.home(ui, body)
        }
        let y = r.bottom() - 29.;
        p.circle_filled(
            pos2(left + 4., y),
            4.,
            if self.job.is_some() {
                c.warning
            } else {
                c.success
            },
        );
        let status = if self.job.is_some() {
            Busy
        } else {
            self.notice.unwrap_or(Ready)
        };
        label(
            ui,
            area(left + 18., y - 16., 220., 32.),
            self.t(status),
            FontId::proportional(14.),
            c.muted,
        );
        if self.output.is_none()
            && ui
                .place(
                    area(right - 248., y - 17., 154., 34.),
                    Button::new(RichText::new(self.t(Formats)).color(c.button())).frame(false),
                )
                .clicked()
        {
            self.show_formats = true;
        }
        if let Some(path) = &self.output {
            let rect = area(left + 185., y - 16., right - left - 330., 32.);
            if ui
                .place(
                    rect,
                    Button::new(format!("{}   {}", self.t(Folder), path.display()))
                        .truncate()
                        .frame(false),
                )
                .clicked()
            {
                #[cfg(windows)]
                let cmd = "explorer.exe";
                #[cfg(target_os = "macos")]
                let cmd = "open";
                #[cfg(not(any(windows, target_os = "macos")))]
                let cmd = "xdg-open";
                if let Err(e) = std::process::Command::new(cmd).arg(path).spawn() {
                    self.error = Some(e.into())
                }
            }
        }
        let version_rect = p.text(
            pos2(right, y),
            Align2::RIGHT_CENTER,
            concat!("v", env!("CARGO_PKG_VERSION")),
            FontId::monospace(14.),
            c.muted,
        );
        if self.updater.is_some()
            && ui
                .interact(
                    version_rect.expand(4.),
                    ui.scope_id().with("auto-update"),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(self.t(if self.settings.disable_updates {
                    UpdatesOff
                } else {
                    UpdatesOn
                }))
                .clicked()
        {
            self.settings.disable_updates = !self.settings.disable_updates;
            self.settings.save();
            self.notice = Some(if self.settings.disable_updates {
                UpdatesOff
            } else {
                UpdatesOn
            });
        }
        if ui.ctx().input(|i| !i.raw.hovered_files.is_empty()) && self.draft.is_none() {
            p.rect_filled(body, 14, c.card.gamma_multiply(0.95));
            p.rect_stroke(body, 14, Stroke::new(2., c.main), StrokeKind::Inside);
            p.text(
                body.center(),
                Align2::CENTER_CENTER,
                self.t(Drop),
                bold(24.),
                c.button(),
            );
        }
    }
    fn home(&mut self, ui: &mut Ui, r: Rect) {
        let c = self.c();
        let p = ui.painter().clone();
        let height = (r.height() * 0.58).clamp(230., 326.);
        let hero = area(r.left(), r.top(), r.width(), height);
        p.rect_filled(hero, 16, c.card);
        let w = (height * 510. / 320.).min(r.width() * 0.5);
        image(
            ui,
            &self.art.illustration,
            Rect::from_center_size(
                pos2(r.right() - w / 2. - 12., hero.center().y),
                vec2(w, w * 320. / 510.),
            ),
        );
        let x = r.left() + if r.width() > 830. { 48. } else { 32. };
        let cy = hero.center().y;
        let narrow = r.width() < 850.;
        let width = r.width() * 0.52 - 34.;
        label(
            ui,
            area(x, cy - 94., width, 60.),
            self.t(Title),
            bold(if narrow { 35. } else { 42. }),
            c.ink,
        );
        let hint = p.layout(
            self.t(Hint).into(),
            FontId::proportional(if narrow { 14. } else { 16. }),
            c.muted,
            width,
        );
        p.galley(pos2(x, cy - 24.), hint, c.muted);
        let bw = if narrow { 148. } else { 168. };
        if action(
            ui,
            c,
            area(x, cy + 40., bw, 48.),
            Icon::Folder,
            self.t(Open),
            true,
        ) {
            self.open()
        }
        if action(
            ui,
            c,
            area(x + bw + 14., cy + 40., bw, 48.),
            Icon::Plus,
            self.t(Create),
            false,
        ) {
            self.draft = Some(Draft {
                level: 2,
                ..Default::default()
            })
        }
        let top = hero.bottom() + 4.;
        icon(ui, pos2(r.left() + 11., top + 30.), Icon::Clock, c.button());
        label(
            ui,
            area(r.left() + 32., top, 300., 60.),
            self.t(Recent),
            bold(19.),
            c.ink,
        );
        if !self.settings.recent.is_empty()
            && ui
                .place(
                    area(r.right() - 130., top + 12., 130., 36.),
                    Button::new(self.t(Clear)).frame(false),
                )
                .clicked()
        {
            self.settings.recent.clear();
            self.settings.save()
        }
        let list = Rect::from_min_max(pos2(r.left(), top + 58.), r.max);
        p.rect_filled(list, 14, c.card);
        if self.settings.recent.is_empty() {
            let y = list.center().y;
            p.text(
                pos2(list.center().x, y - 13.),
                Align2::CENTER_CENTER,
                self.t(Empty),
                FontId::proportional(15.),
                c.muted,
            );
            p.text(
                pos2(list.center().x, y + 15.),
                Align2::CENTER_CENTER,
                "ZIP  ·  7Z  ·  RAR  ·  TAR  ·  ISO  ·  CAB  ·  ZST  ·  …",
                FontId::monospace(13.),
                c.muted,
            );
        } else {
            let mut child = ui.new_child(UiBuilder::new().max_rect(list.shrink(8.)));
            let mut open = None;
            ScrollArea::vertical().show(&mut child, |ui| {
                for path in &self.settings.recent {
                    let (row, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 52.), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(row, 8, c.tint());
                    }
                    icon(
                        ui,
                        row.left_center() + vec2(21., 0.),
                        Icon::File,
                        c.button(),
                    );
                    let text = area(row.left() + 44., row.top() + 3., row.width() - 56., 23.);
                    label(ui, text, filename(path), bold(16.), c.ink);
                    label(
                        ui,
                        text.translate(vec2(0., 22.)),
                        path.display(),
                        FontId::proportional(13.),
                        c.muted,
                    );
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        open = Some(path.clone())
                    }
                }
            });
            if let Some(path) = open {
                self.start(crate::Action::Open(path))
            }
        }
    }
}
