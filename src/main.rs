#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(test)]
mod artwork;
mod browser;
mod delivery;
mod dialogs;
#[cfg(target_os = "macos")]
mod finder;
mod i18n;
mod model_view;
mod ui;
mod usb;
mod vi;

use eframe::egui::{self, Context, ViewportBuilder};
use i18n::{Key, Lang};
use serde::{Deserialize, Serialize};
use spacelibre_zip::archive::{self, Catalog, Error, Progress};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
    time::Duration,
};
use vi::{Art, Palette};

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    disable_updates: bool,
    lang: Lang,
    theme: usize,
    recent: Vec<PathBuf>,
}
fn config() -> Option<PathBuf> {
    #[cfg(feature = "preview")]
    if std::env::var_os("EFRAME_SCREENSHOT_TO").is_some() {
        return None;
    }
    Some(
        dirs::config_dir()?
            .join("spacelibre-zip")
            .join("settings.json"),
    )
}
impl Settings {
    fn load() -> Self {
        let mut s: Self = config()
            .and_then(|p| fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        #[cfg(feature = "preview")]
        if config().is_none() {
            s.lang = std::env::var("ZIP_LANG")
                .ok()
                .and_then(|s| {
                    if s == "tw" {
                        Some(Lang::Hant)
                    } else {
                        Lang::from_tag(&s)
                    }
                })
                .unwrap_or(Lang::Hans);
            s.theme = std::env::var("ZIP_THEME")
                .ok()
                .and_then(|x| x.parse().ok())
                .unwrap_or_default();
        }
        s.theme %= vi::themes().len();
        s
    }
    fn save(&self) {
        if let Some(p) = config()
            && let Ok(b) = serde_json::to_vec_pretty(self)
            && fs::create_dir_all(p.parent().unwrap()).is_ok()
        {
            let _ = fs::write(p, b);
        }
    }
}
#[derive(Default)]
struct Draft {
    format: usize,
    choosing: bool,
    split: bool,
    volume_mib: u64,
    zip_layout: u8,
    solid_pna: bool,
    native_pna: bool,
    standard_dsk: bool,
    atr_layout: archive::AtrLayout,
    ha_hsc: bool,
    cpt_resource_forks: bool,
    journal: bool,
    previous: Option<PathBuf>,
    paths: Vec<PathBuf>,
    level: usize,
    encrypt: bool,
    password: String,
    confirm: String,
}
impl Draft {
    fn add(&mut self, paths: Vec<PathBuf>) {
        for path in paths {
            if !self.paths.contains(&path) {
                self.paths.push(path)
            }
        }
    }
}

enum Action {
    Snapshot(PathBuf, usize),
    Open(PathBuf),
    Create(Draft, PathBuf),
    Unpack(Option<PathBuf>),
}
enum Outcome {
    Opened(PathBuf, Catalog, bool, bool),
    ImageOnly(PathBuf, Error),
    Unpacked(Option<PathBuf>),
}
struct Job {
    progress: Arc<Progress>,
    rx: Receiver<Result<Outcome, Error>>,
    retry: Option<PathBuf>,
}
struct App {
    usb: Option<usb::Picker>,
    picker_only: bool,
    updater: Option<delivery::Updater>,
    settings: Settings,
    show_formats: bool,
    format_query: String,
    language_query: String,
    colors: Vec<Palette>,
    art: Art,
    view: Option<browser::View>,
    draft: Option<Draft>,
    ask: Option<Action>,
    password: String,
    job: Option<Job>,
    notice: Option<Key>,
    error: Option<Error>,
    output: Option<PathBuf>,
}
fn filename(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into()
}
fn bytes(n: u64) -> String {
    let mut f = n as f64;
    for u in ["B", "KiB", "MiB", "GiB", "TiB"] {
        if f < 1024. {
            return if u == "B" {
                format!("{n} B")
            } else {
                format!("{f:.1} {u}")
            };
        }
        f /= 1024.;
    }
    format!("{n} B")
}
impl App {
    fn new(ctx: &Context, settings: Settings) -> Self {
        vi::fonts(ctx, settings.lang);
        let colors = vi::themes();
        let c = colors[settings.theme];
        c.style(ctx);
        let mut app = Self {
            usb: None,
            picker_only: false,
            updater: delivery::Updater::new(),
            show_formats: false,
            format_query: String::new(),
            language_query: String::new(),
            settings,
            colors,
            art: Art::new(ctx, c),
            view: None,
            draft: None,
            ask: None,
            password: String::new(),
            job: None,
            notice: None,
            error: None,
            output: None,
        };
        let mut args = std::env::args_os().skip(1).peekable();
        #[cfg(windows)]
        if args.peek().is_some_and(|x| x == "--usb-picker") {
            args.next();
            app.picker_only = true;
            app.updater = None;
            if let (Some(path), None) = (args.next(), args.next()) {
                app.usb = Some(usb::Picker::new(path.into()));
            }
            return app;
        }
        if let Err(e) = delivery::upgrade_shortcuts(app.settings.lang) {
            app.error = Some(e.into());
        }
        let explicit = args.peek().is_some_and(|x| x == "--quick-zip");
        if explicit {
            args.next();
        }
        let paths: Vec<_> = args.map(PathBuf::from).collect();
        if explicit || delivery::nautilus() {
            match delivery::quick_destination(&paths) {
                Ok(path) => app.start(Action::Create(
                    Draft {
                        level: 2,
                        paths,
                        ..Default::default()
                    },
                    path,
                )),
                Err(err) => app.error = Some(err),
            }
            return app;
        }
        let paths: Vec<_> = paths.into_iter().filter(|p| p.exists()).collect();
        #[cfg(feature = "preview")]
        if config().is_none() && paths.len() == 1 && archive::supported(&paths[0]) {
            let p = paths[0].clone();
            app.view = Some(browser::View::new(
                p.clone(),
                archive::inspect(&p, "", &Progress::default()).unwrap(),
            ));
            return app;
        }
        app.drop_paths(paths);
        app
    }
    fn c(&self) -> Palette {
        self.colors[self.settings.theme]
    }
    fn t(&self, key: Key) -> &'static str {
        self.settings.lang.t(key)
    }
    fn reset(&mut self) {
        self.notice = None;
        self.error = None;
        self.output = None
    }
    fn drop_paths(&mut self, mut paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if self.draft.is_none()
            && paths.len() > 1
            && let Some(i) = paths.iter().position(|p| archive::supported(p))
        {
            paths.swap(0, i);
        }
        if self.draft.is_none()
            && (paths.len() == 1 || archive::same_set(&paths))
            && paths[0].is_file()
            && (archive::supported(&paths[0]) || archive::optical::identify(&paths[0]).is_some())
        {
            self.start(Action::Open(paths[0].clone()));
        } else {
            self.draft
                .get_or_insert_with(|| Draft {
                    level: 2,
                    ..Default::default()
                })
                .add(paths)
        }
    }
    fn open(&mut self) {
        if let Some(p) = rfd::FileDialog::new()
            .set_title(self.t(Key::Open))
            .add_filter(self.t(Key::Formats), &archive::extensions())
            .add_filter("*", &["*"])
            .pick_file()
        {
            self.start(Action::Open(p))
        }
    }
    fn request_unpack(&mut self, parent: Option<PathBuf>) {
        let Some(v) = &self.view else { return };
        let action = Action::Unpack(parent);
        if v.catalog.entries.iter().any(|e| {
            e.encrypted
                && (matches!(action, Action::Unpack(None))
                    || archive::selected(&e.name, &v.selection))
        }) || v.protected
        {
            self.ask = Some(action);
        } else {
            self.start(action)
        }
    }
    fn start(&mut self, action: Action) {
        if self.job.is_some() {
            return;
        }
        self.reset();
        let mut password = std::mem::take(&mut self.password);
        let retry = if let Action::Open(p) = &action {
            Some(p.clone())
        } else {
            None
        };
        let source = self
            .view
            .as_ref()
            .map(|v| (v.path.clone(), v.catalog.clone(), v.selection.clone()));
        let (tx, rx) = mpsc::channel();
        let progress = Arc::new(Progress::default());
        let p = progress.clone();
        std::thread::spawn(move || {
            let run = move || -> Result<Outcome, Error> {
                let (path, created) = match action {
                    Action::Snapshot(path, n) => {
                        let cat = archive::inspect_snapshot(&path, "", Some(n), &p)?;
                        return Ok(Outcome::Opened(path, cat, false, false));
                    }
                    Action::Open(path) => (path, false),
                    Action::Create(d, path) => {
                        password = if d.encrypt { d.password } else { String::new() };
                        let level = [0, 1, 6, 9][d.level];
                        let created = if d.journal
                            && archive::FORMATS[d.format].kind == archive::Kind::Zpaq
                        {
                            archive::create_zpaq_journal(
                                &d.paths,
                                &path,
                                d.previous.as_deref(),
                                &p,
                            )?;
                            path.clone()
                        } else if d.split
                            && d.native_pna
                            && archive::FORMATS[d.format].kind == archive::Kind::Pna
                        {
                            archive::create_split_pna(
                                &d.paths,
                                &path,
                                d.volume_mib << 20,
                                d.solid_pna,
                                &p,
                            )?
                            .into_iter()
                            .next()
                            .ok_or(Error::Changed)?
                        } else if d.solid_pna
                            && archive::FORMATS[d.format].kind == archive::Kind::Pna
                        {
                            archive::create_solid_pna(
                                &d.paths,
                                &path,
                                d.split.then_some(d.volume_mib << 20),
                                &p,
                            )?
                            .into_iter()
                            .next()
                            .ok_or(Error::Changed)?
                        } else if archive::FORMATS[d.format].kind == archive::Kind::Cpt
                            && d.cpt_resource_forks
                        {
                            if !password.is_empty() {
                                return Err(Error::Unsupported);
                            }
                            archive::create_cpt_forks(
                                &d.paths,
                                &path,
                                d.split.then_some(d.volume_mib << 20),
                                &p,
                            )?
                            .into_iter()
                            .next()
                            .ok_or(Error::Changed)?
                        } else if archive::FORMATS[d.format].kind == archive::Kind::Ha && d.ha_hsc {
                            if !password.is_empty() {
                                return Err(Error::Unsupported);
                            }
                            archive::create_ha_hsc(
                                &d.paths,
                                &path,
                                d.split.then_some(d.volume_mib << 20),
                                &p,
                            )?
                            .into_iter()
                            .next()
                            .ok_or(Error::Changed)?
                        } else if archive::FORMATS[d.format].kind == archive::Kind::Atr {
                            if !password.is_empty() {
                                return Err(Error::Unsupported);
                            }
                            archive::create_atr(
                                &d.paths,
                                &path,
                                d.atr_layout,
                                d.split.then_some(d.volume_mib << 20),
                                &p,
                            )?
                            .into_iter()
                            .next()
                            .ok_or(Error::Changed)?
                        } else if d.split || archive::FORMATS[d.format].kind == archive::Kind::Swm {
                            let split = match (archive::FORMATS[d.format].kind, d.zip_layout) {
                                (archive::Kind::Zip, 1) => archive::create_split_zip,
                                (archive::Kind::Zip, 2) => archive::create_split_zip64,
                                _ => archive::create_volumes,
                            };
                            let parts =
                                split(&d.paths, &path, level, &password, d.volume_mib << 20, &p)?;
                            parts.into_iter().next().ok_or(Error::Changed)?
                        } else {
                            archive::create(&d.paths, &path, level, &password, &p)?;
                            path
                        };
                        (created, true)
                    }
                    Action::Unpack(parent) => {
                        let (path, cat, mut selection) = source.ok_or(Error::Changed)?;
                        if parent.is_none() {
                            selection.clear()
                        }
                        return archive::unpack(
                            &path,
                            &cat,
                            &password,
                            &selection,
                            parent.as_deref(),
                            &p,
                        )
                        .map(Outcome::Unpacked);
                    }
                };
                let cat = match archive::inspect(&path, &password, &p) {
                    Ok(c) => c,
                    Err(e)
                        if !created
                            && !matches!(e, Error::Cancelled)
                            && archive::optical::identify(&path)
                                == Some(archive::optical::Image::Hybrid) =>
                    {
                        return Ok(Outcome::ImageOnly(path, e));
                    }
                    Err(e) => return Err(e),
                };
                Ok(Outcome::Opened(
                    path,
                    cat,
                    created,
                    !created && !password.is_empty(),
                ))
            };
            let _ = tx.send(run());
        });
        self.job = Some(Job {
            progress,
            rx,
            retry,
        });
    }
    fn poll(&mut self, ctx: &Context) {
        let Some(job) = &self.job else { return };
        let result = match job.rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(50));
                return;
            }
            Err(_) => Err(Error::Other(self.t(Key::Failed).into())),
        };
        let retry = job.retry.clone();
        self.job = None;
        match result {
            Ok(Outcome::Opened(path, catalog, created, protected)) => {
                let recent = &mut self.settings.recent;
                recent.retain(|p| p != &path);
                recent.insert(0, path.clone());
                recent.truncate(16);
                self.settings.save();
                let mut view = browser::View::new(path, catalog);
                view.protected = protected;
                self.view = Some(view);
                if created {
                    self.notice = Some(Key::Created)
                }
            }
            Ok(Outcome::Unpacked(path)) => {
                self.notice = Some(if path.is_some() {
                    Key::Done
                } else {
                    Key::Checked
                });
                self.output = path;
            }
            Ok(Outcome::ImageOnly(path, e)) => {
                let mut view = browser::View::new(path, Catalog::default());
                view.unavailable = Some(e);
                self.view = Some(view);
            }
            Err(Error::Cancelled) => self.notice = Some(Key::Cancelled),
            Err(Error::Password) if retry.is_some() => self.ask = retry.map(Action::Open),
            Err(e) => self.error = Some(e),
        }
    }
}
impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.usb.is_some() || self.picker_only {
            let c = self.c();
            ui.disable();
            self.screen(ui);
            if self
                .usb
                .as_mut()
                .is_none_or(|picker| picker.show(&ctx, c, self.settings.lang))
            {
                self.usb = None;
                if self.picker_only {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close)
                }
            }
            return;
        }
        self.poll(&ctx);
        if !self.settings.disable_updates
            && let Some(service) = &mut self.updater
        {
            let idle = self.job.is_none()
                && self.draft.is_none()
                && self.ask.is_none()
                && !self.view.as_ref().is_some_and(|v| v.protected)
                && self.error.is_none()
                && !self.show_formats
                && !ctx.input(|i| i.viewport().close_requested());
            let reopen = self
                .view
                .as_ref()
                .filter(|v| !v.protected)
                .map(|v| v.path.as_path());
            match service.poll(&ctx, idle, self.settings.lang, reopen) {
                Ok(true) => {
                    self.settings.save();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
                Err(_) => self.notice = Some(Key::UpdateFailed),
                _ => {}
            }
        }
        if !self.show_formats && self.job.is_none() && self.ask.is_none() && self.error.is_none() {
            self.drop_paths(ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .map(|f| f.path().to_owned())
                    .collect()
            }));
            if self.draft.is_none() {
                #[cfg(target_os = "macos")]
                if self.job.is_none() {
                    self.drop_paths(finder::take(&ctx));
                }
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::O)) {
                    self.open()
                }
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::N)) {
                    self.draft = Some(Draft {
                        level: 2,
                        ..Default::default()
                    })
                }
            }
        }
        self.screen(ui);
        self.dialogs(&ctx);
    }
}
fn main() -> eframe::Result {
    let settings = Settings::load();
    let icon = vi::themes()[settings.theme].icon();
    let size = [1060., 706.];
    #[cfg(feature = "preview")]
    let size = if std::env::var_os("ZIP_SMALL").is_some() {
        [780., 560.]
    } else {
        size
    };
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size(size)
            .with_min_inner_size([780., 560.])
            .with_icon(icon)
            .with_drag_and_drop(true),
        ..Default::default()
    };
    #[cfg(target_os = "macos")]
    let _documents = finder::listen();
    eframe::run_native(
        "spacelibre ZIP",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(&cc.egui_ctx, settings)))),
    )
}
