use crate::{
    App,
    archive::{Catalog, Entry},
    bytes, filename,
    i18n::Key::*,
    ui::*,
    vi::bold,
};
use eframe::egui::*;
use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    sync::Arc,
};

pub struct View {
    pub path: PathBuf,
    pub catalog: Arc<Catalog>,
    pub selection: HashSet<String>,
    pub protected: bool,
    viewer: Option<crate::model_view::Viewer>,
    image: Option<crate::archive::optical::Image>,
    pub unavailable: Option<crate::archive::Error>,
    folder: String,
    query: String,
    rows: Vec<Entry>,
    sort: usize,
    reverse: bool,
}
impl View {
    pub fn new(path: PathBuf, cat: Catalog) -> Self {
        let mut v = Self {
            image: if cat.volumes <= 1
                && crate::archive::format(&path).is_none_or(|f| {
                    matches!(
                        f.kind,
                        crate::archive::Kind::Iso
                            | crate::archive::Kind::Udf
                            | crate::archive::Kind::Fat
                    )
                }) {
                crate::archive::optical::identify(&path)
            } else {
                None
            },
            viewer: (cat.mesh.is_some()
                || cat.entries.iter().any(|e| e.name == "scene.json")
                    && crate::archive::format(&path)
                        .is_some_and(|f| f.kind == crate::archive::Kind::Glb))
            .then(crate::model_view::Viewer::default),
            unavailable: None,
            path,
            catalog: Arc::new(cat),
            selection: HashSet::new(),
            protected: false,
            folder: String::new(),
            query: String::new(),
            rows: vec![],
            sort: 0,
            reverse: false,
        };
        v.rebuild();
        v
    }
    fn rebuild(&mut self) {
        self.selection.clear();
        let mut dirs = BTreeMap::new();
        self.rows.clear();
        let q = self.query.to_lowercase();
        for e in &self.catalog.entries {
            if !q.is_empty() {
                if e.name.to_lowercase().contains(&q) {
                    self.rows.push(e.clone())
                }
                continue;
            }
            let Some(tail) = e.name.strip_prefix(&self.folder) else {
                continue;
            };
            if let Some((sub, _)) = tail.split_once('/') {
                let name = format!("{}{sub}", self.folder);
                let dir = dirs.entry(name.clone()).or_insert_with(|| Entry {
                    name,
                    dir: true,
                    size: 0,
                    packed: None,
                    encrypted: false,
                });
                dir.size += e.size;
                dir.encrypted |= e.encrypted;
            } else if e.dir {
                dirs.entry(e.name.clone()).or_insert_with(|| e.clone());
            } else {
                self.rows.push(e.clone())
            }
        }
        self.rows.extend(dirs.into_values());
        self.sort_rows();
    }
    fn sort_rows(&mut self) {
        let (sort, reverse) = (self.sort, self.reverse);
        self.rows.sort_by(|a, b| {
            let cmp = match sort {
                1 => a.size.cmp(&b.size),
                2 => a.packed.cmp(&b.packed),
                _ => a.name.cmp(&b.name),
            };
            b.dir
                .cmp(&a.dir)
                .then(if reverse { cmp.reverse() } else { cmp })
        })
    }
    fn navigate(&mut self, folder: String) {
        self.folder = folder;
        self.query.clear();
        self.rebuild()
    }
}
impl App {
    pub fn browser(&mut self, ui: &mut Ui, r: Rect) {
        let c = self.c();
        let lang = self.settings.lang;
        let t = |k| lang.t(k);
        let p = ui.painter().clone();
        let (x, y, w) = (r.left(), r.top(), r.width());
        if action(ui, c, area(x, y, 108., 40.), Icon::Back, t(Home), false) {
            self.view = None;
            self.reset();
            return;
        }
        let v = self.view.as_mut().unwrap();
        label(
            ui,
            area(x + 126., y, w - 458., 40.),
            filename(&v.path),
            bold(22.),
            c.ink,
        );
        let test = v.unavailable.is_none()
            && action(
                ui,
                c,
                area(r.right() - 318., y, 148., 40.),
                Icon::Test,
                t(Check),
                false,
            );
        let extract = v.unavailable.is_none()
            && action(
                ui,
                c,
                area(r.right() - 160., y, 160., 40.),
                Icon::Extract,
                t(if v.selection.is_empty() {
                    Extract
                } else {
                    ExtractSome
                }),
                true,
            );
        let mut y = y + 58.;
        if let Some(viewer) = &mut v.viewer {
            if viewer.show(
                ui,
                area(x, y, w, r.bottom() - y),
                c,
                v.catalog.mesh.as_ref(),
                lang.model_labels(),
            ) {
                v.selection.clear();
                if test {
                    self.request_unpack(None)
                }
                if extract
                    && let Some(folder) = rfd::FileDialog::new().set_title(t(Target)).pick_folder()
                {
                    self.request_unpack(Some(folder))
                }
                return;
            }
            y += 48.;
        }
        if let Some(image) = v.image {
            use crate::{
                archive::optical::Image,
                usb::{Picker, Text},
            };
            let m = Text::new(lang);
            let can_write = image == Image::Hybrid;
            let banner = area(x, y, w, 54.);
            p.rect_filled(banner, 9, c.tint());
            let info = if can_write { m.hybrid } else { m.data };
            let message = area(x + 14., y, w - if can_write { 206. } else { 28. }, 54.);
            label(ui, message, info, FontId::proportional(15.), c.ink);
            ui.interact(message, ui.scope_id().with("usb-info"), Sense::hover())
                .on_hover_text(info);
            if can_write
                && action(
                    ui,
                    c,
                    area(r.right() - 184., y + 7., 174., 40.),
                    Icon::Usb,
                    m.write,
                    false,
                )
            {
                let path = v.path.clone();
                #[cfg(windows)]
                match crate::usb::elevate(&path) {
                    Result::Ok(true) => return,
                    Err(e) => {
                        self.error = Some(e.into());
                        return;
                    }
                    Result::Ok(false) => {}
                }
                self.usb = Some(Picker::new(path));
                return;
            }
            y += 66.;
        }
        if let Some(error) = &v.unavailable {
            label(
                ui,
                area(x, y, w, 40.),
                format!("{} · {}", t(Open), lang.error(error)),
                FontId::proportional(15.),
                c.danger,
            );
            return;
        }
        let back = area(x, y, 42., 36.);
        p.rect_filled(back, 7, c.card);
        icon(
            ui,
            back.center(),
            Icon::Back,
            if v.folder.is_empty() && v.query.is_empty() {
                c.muted
            } else {
                c.button()
            },
        );
        if ui
            .interact(back, ui.scope_id().with("up"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked()
        {
            if v.query.is_empty() {
                let parent = v
                    .folder
                    .trim_end_matches('/')
                    .rsplit_once('/')
                    .map_or(String::new(), |(p, _)| format!("{p}/"));
                v.navigate(parent);
            } else {
                v.query.clear();
                v.rebuild()
            }
        }
        let mut extra = 0.;
        if let Some(current) = v.catalog.snapshot {
            let count = v.catalog.history.len();
            let mut choice = current;
            extra = 214.;
            let mut versions = ui.new_child(
                UiBuilder::new()
                    .max_rect(area(x + 50., y, extra - 8., 36.))
                    .layout(Layout::left_to_right(Align::Center)),
            );
            ComboBox::from_id_salt("journal-history")
                .width(extra - 8.)
                .selected_text(format!("{} {current} / {count}", t(Snapshot)))
                .show_ui(&mut versions, |ui| {
                    let height = ui.spacing().interact_size.y;
                    ScrollArea::vertical()
                        .id_salt("versions")
                        .max_height(240.)
                        .show_rows(ui, height, count, |ui, rows| {
                            for i in rows {
                                let n = count - i;
                                let date = v.catalog.history[n - 1].to_string();
                                let title = format!(
                                    "#{n}   {}-{}-{}  {}:{}:{} UTC",
                                    &date[..4],
                                    &date[4..6],
                                    &date[6..8],
                                    &date[8..10],
                                    &date[10..12],
                                    &date[12..]
                                );
                                ui.selectable_value(&mut choice, n, title);
                            }
                        });
                });
            if choice != current {
                let path = v.path.clone();
                self.start(crate::Action::Snapshot(path, choice));
                return;
            }
        }
        let path = area(x + 50. + extra, y, w - 306. - extra, 36.);
        p.rect_filled(path, 7, c.card);
        label(
            ui,
            path.shrink2(vec2(12., 0.)),
            format!("/{}", v.folder),
            FontId::proportional(15.),
            c.ink,
        );
        if ui
            .interact(path, ui.scope_id().with("root"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked()
        {
            v.navigate(String::new())
        }
        let response = ui.place(
            area(r.right() - 244., y, 244., 36.),
            TextEdit::singleline(&mut v.query)
                .hint_text(t(Search))
                .margin(Margin::symmetric(12, 8))
                .desired_width(244.),
        );
        if response.changed() {
            v.rebuild()
        }
        if ui
            .ctx()
            .input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F))
        {
            response.request_focus();
        }
        let y = y + 50.;
        let table = area(x, y, w, r.bottom() - y - 40.);
        p.rect_filled(table, 12, c.card);
        let mut all = !v.rows.is_empty() && v.selection.len() == v.rows.len();
        if ui
            .place(
                area(x + 12., y + 4., 32., 32.),
                Checkbox::without_text(&mut all),
            )
            .changed()
            || (!response.has_focus()
                && ui
                    .ctx()
                    .input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A)))
        {
            if all || !response.has_focus() && ui.ctx().input(|i| i.modifiers.command) {
                v.selection = v.rows.iter().map(|e| e.name.clone()).collect()
            } else {
                v.selection.clear()
            }
        }
        let columns = [x + 52., r.right() - 288., r.right() - 148.];
        for (i, k) in [Name, Size, Packed].into_iter().enumerate() {
            let col = area(columns[i], y, 120., 40.);
            let suffix = if i != v.sort {
                ""
            } else if v.reverse {
                "  ↓"
            } else {
                "  ↑"
            };
            label(ui, col, format!("{}{suffix}", t(k)), bold(14.), c.muted);
            if ui
                .interact(col, ui.scope_id().with(("sort", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                v.reverse = i == v.sort && !v.reverse;
                v.sort = i;
                v.sort_rows();
            }
        }
        p.hline(table.x_range(), y + 40., Stroke::new(1., c.line));
        if v.rows.is_empty() {
            p.text(
                table.center(),
                Align2::CENTER_CENTER,
                t(if v.query.is_empty() { Blank } else { Nothing }),
                FontId::proportional(16.),
                c.muted,
            );
        }
        let body = Rect::from_min_max(pos2(x, y + 42.), table.max - vec2(0., 4.));
        let mut list = ui.new_child(UiBuilder::new().max_rect(body));
        list.spacing_mut().item_spacing.y = 0.;
        let mut enter = None;
        ScrollArea::vertical()
            .id_salt((&v.path, &v.folder, &v.query))
            .show_rows(&mut list, 42., v.rows.len(), |ui, range| {
                for i in range {
                    let e = &v.rows[i];
                    let (row, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::click());
                    let chosen = v.selection.contains(&e.name);
                    let color = if chosen {
                        c.tint()
                    } else if resp.hovered() {
                        c.surface
                    } else {
                        c.card
                    };
                    ui.painter().rect_filled(row, 4, color);
                    let mut checked = chosen;
                    let check = ui.place(
                        area(x + 12., row.top() + 5., 32., 32.),
                        Checkbox::without_text(&mut checked),
                    );
                    icon(
                        ui,
                        pos2(columns[0] + 10., row.center().y),
                        if e.dir { Icon::Folder } else { Icon::File },
                        if e.dir { c.button() } else { c.muted },
                    );
                    let title = if v.query.is_empty() {
                        e.name.strip_prefix(&v.folder).unwrap_or(&e.name)
                    } else {
                        &e.name
                    };
                    label(
                        ui,
                        area(
                            columns[0] + 31.,
                            row.top(),
                            columns[1] - columns[0] - 72.,
                            42.,
                        ),
                        title,
                        FontId::proportional(15.),
                        c.ink,
                    );
                    if e.encrypted {
                        icon(
                            ui,
                            pos2(columns[1] - 25., row.center().y),
                            Icon::Lock,
                            c.warning,
                        )
                    }
                    for (x, value) in [
                        (columns[1], Some(e.size)),
                        (columns[2], if e.dir { None } else { e.packed }),
                    ] {
                        label(
                            ui,
                            area(x, row.top(), 124., 42.),
                            value.map(bytes).unwrap_or_else(|| "—".into()),
                            FontId::monospace(14.),
                            c.muted,
                        );
                    }
                    if e.dir && resp.clicked() {
                        enter = Some(format!("{}/", e.name));
                    } else if check.changed() || resp.clicked() {
                        if chosen {
                            v.selection.remove(&e.name);
                        } else {
                            v.selection.insert(e.name.clone());
                        }
                    }
                    resp.on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(&e.name);
                }
            });
        if let Some(folder) = enter {
            v.navigate(folder)
        }
        let mut summary = format!(
            "{} {}     ·     {}  {}     ·     {}  {}     ·     {}  {}",
            v.rows.len(),
            t(Items),
            t(Selected),
            v.selection.len(),
            t(Size),
            bytes(v.catalog.size),
            t(Packed),
            bytes(v.catalog.packed)
        );
        if v.catalog.volumes > 1 {
            summary.push_str(&format!("     ·     {}  {}", t(Parts), v.catalog.volumes));
        }
        label(
            ui,
            area(x, r.bottom() - 36., w, 36.),
            summary,
            FontId::proportional(14.),
            c.muted,
        );
        if test {
            self.request_unpack(None)
        }
        if extract && let Some(folder) = rfd::FileDialog::new().set_title(t(Target)).pick_folder() {
            self.request_unpack(Some(folder))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn implicit_folders_and_search() {
        let mut cat = Catalog::default();
        for name in ["abc/a.txt", "abc/nested/b.txt", "d.txt"] {
            cat.entries.push(Entry {
                name: name.into(),
                dir: false,
                size: 123,
                packed: None,
                encrypted: false,
            });
        }
        let mut v = View::new("sample.zip".into(), cat);
        assert_eq!(v.rows.len(), 2);
        assert_eq!(v.rows[0].size, 246);
        v.navigate("abc/".into());
        assert_eq!(v.rows[0].name, "abc/nested");
        v.query = "B.TXT".into();
        v.rebuild();
        assert_eq!(v.rows.len(), 1);
        assert_eq!(v.rows[0].name, "abc/nested/b.txt");
    }
}
