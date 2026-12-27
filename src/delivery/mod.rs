//! User-local offline installation and side-by-side updates. No replacement of
//! running executables and no elevated service, scheduled job or login item.
mod feed;
mod quick;
mod setup;
mod shell;
#[cfg(test)]
mod tests;
pub use quick::{nautilus, quick_destination};

use crate::{Key, Lang};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Cursor, Read, Write},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};
use zip::ZipArchive;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const LIMIT: u64 = 192 << 20;
#[cfg(windows)]
const DESKTOP: &str = "spacelibre-zip.exe";
#[cfg(not(windows))]
const DESKTOP: &str = "spacelibre-zip";
#[cfg(target_os = "macos")]
const BIN_DIR: &str = "SpaceLibre ZIP.app/Contents/MacOS";
#[cfg(not(target_os = "macos"))]
const BIN_DIR: &str = "bin";
fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "SpaceLibre ZIP package")
}
fn version(s: &str) -> io::Result<[u32; 3]> {
    let mut result = [0; 3];
    let mut parts = s.split('.');
    for n in &mut result {
        let p = parts.next().ok_or_else(invalid)?;
        *n = p.parse().map_err(|_| invalid())?;
        if n.to_string() != p {
            return Err(invalid());
        }
    }
    if parts.next().is_some() {
        return Err(invalid());
    }
    Ok(result)
}
fn root() -> io::Result<PathBuf> {
    Ok(dirs::data_local_dir()
        .ok_or_else(invalid)?
        .join("SpaceLibreZIP")
        .join("desktop"))
}
fn executable(base: &Path, v: &str) -> PathBuf {
    base.join(format!("v{v}")).join(BIN_DIR).join(DESKTOP)
}
fn lock(base: &Path) -> io::Result<fs::File> {
    fs::create_dir_all(base)?;
    let guard = fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(base.join("install.lock"))?;
    guard.try_lock().map_err(io::Error::other)?;
    Ok(guard)
}
fn check_version(base: &Path, new: &str) -> io::Result<()> {
    let next = version(new)?;
    match fs::read_to_string(base.join("current")) {
        Ok(old) if version(&old)? > next => Err(invalid()),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}
struct Package {
    version: String,
    bytes: Vec<u8>,
}
struct Ready {
    version: String,
    exe: PathBuf,
    digest: String,
}
fn checksum(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(hex, "{byte:02x}").unwrap();
    }
    hex
}
impl Package {
    fn verified(v: &str, bytes: Vec<u8>, sha: &str) -> io::Result<Self> {
        version(v)?;
        if bytes.len() as u64 > LIMIT || checksum(&bytes) != sha {
            return Err(invalid());
        }
        Ok(Self {
            version: v.into(),
            bytes,
        })
    }
    fn stage(self, base: &Path) -> io::Result<Ready> {
        let _guard = lock(base)?;
        check_version(base, &self.version)?;
        let tmp = tempfile::tempdir_in(base)?;
        let bin = tmp.path().join(BIN_DIR);
        fs::create_dir_all(&bin)?;
        let mut zip = ZipArchive::new(Cursor::new(self.bytes))?;
        let server = DESKTOP.replace("spacelibre-zip", "spacelibre-zip-mcp");
        let mut remaining = 512u64 << 20;
        let mut files = vec![];
        // No paths from the ZIP directory are ever joined to the install path.
        let guide = zip
            .file_names()
            .any(|s| s.is_ok_and(|name| name == "docs/install.md"));
        for name in [
            DESKTOP,
            &server,
            "LICENSE",
            "LGPL-2.1.txt",
            "LZMS-NOTICE.md",
            "ms-compress-0.2.1.crate",
            "source.zip",
            "README.md",
            "docs/README.md",
            "docs/mcp.md",
            "docs/formats.tsv",
            "skills/spacelibre-zip/SKILL.md",
            "skills/spacelibre-zip/agents/openai.yaml",
        ]
        .into_iter()
        .chain(guide.then_some("docs/install.md"))
        {
            let mut file = zip.by_name(name)?;
            let size = file.size();
            if size == 0 || size > remaining || !file.is_file() || file.is_symlink() {
                return Err(invalid());
            }
            remaining -= size;
            let dest = bin.join(name);
            fs::create_dir_all(dest.parent().unwrap())?;
            let mut out = fs::File::create_new(&dest)?;
            if io::copy(&mut file.by_ref().take(size + 1), &mut out)? != size {
                return Err(invalid());
            }
            out.sync_all()?;
            #[cfg(unix)]
            if name == DESKTOP || name == server {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&dest, fs::Permissions::from_mode(0o755))?;
            }
            files.push(Path::new(BIN_DIR).join(name));
        }
        let mut source = ZipArchive::new(fs::File::open(bin.join("source.zip"))?)?;
        let mut manifest = String::new();
        source
            .by_name("Cargo.toml")?
            .take(1 << 20)
            .read_to_string(&mut manifest)?;
        if !manifest
            .lines()
            .any(|line| line == format!("version = \"{}\"", self.version))
        {
            return Err(invalid());
        }
        drop(source);
        #[cfg(target_os = "macos")]
        {
            let plist = Path::new(BIN_DIR).parent().unwrap().join("Info.plist");
            fs::write(
                tmp.path().join(&plist),
                include_str!("Info.plist").replace("@VERSION@", &self.version),
            )?;
            files.push(plist);
        }
        let digest = checksum(&fs::read(bin.join(DESKTOP))?);
        let dest = base.join(format!("v{}", self.version));
        if dest.try_exists()? {
            // Idempotent retries must not launch a stale or modified installation.
            if dest.symlink_metadata()?.file_type().is_symlink() {
                return Err(invalid());
            }
            for rel in files {
                let old = dest.join(&rel);
                let new = tmp.path().join(rel);
                if !old.symlink_metadata()?.is_file()
                    || old.metadata()?.len() != new.metadata()?.len()
                    || fs::read(old)? != fs::read(new)?
                {
                    return Err(invalid());
                }
            }
        } else {
            fs::rename(tmp.path(), dest)?;
        }
        Ok(Ready {
            exe: executable(base, &self.version),
            version: self.version,
            digest,
        })
    }
}
impl Ready {
    fn launch(self, language: Lang, reopen: Option<&Path>) -> io::Result<()> {
        let base = root()?;
        self.activate(
            &base,
            |exe| shell::register(exe, language),
            |exe| {
                let mut cmd = Command::new(exe);
                if let Some(path) = reopen {
                    cmd.arg(path.canonicalize().unwrap_or_else(|_| path.to_owned()));
                }
                cmd.current_dir(&base).spawn()?;
                Ok(())
            },
        )
    }
    fn activate(
        self,
        base: &Path,
        register: impl Fn(&Path) -> io::Result<()>,
        start: impl FnOnce(&Path) -> io::Result<()>,
    ) -> io::Result<()> {
        let _guard = lock(base)?;
        check_version(base, &self.version)?;
        if self.exe != executable(base, &self.version)
            || !self.exe.symlink_metadata()?.is_file()
            || self.exe.metadata()?.len() > LIMIT
            || checksum(&fs::read(&self.exe)?) != self.digest
        {
            return Err(invalid());
        }
        let prior = fs::read_to_string(base.join("current")).ok();
        let mut marker = tempfile::NamedTempFile::new_in(base)?;
        marker.write_all(self.version.as_bytes())?;
        marker.as_file().sync_all()?;
        let apply = || -> io::Result<()> {
            register(&self.exe)?;
            marker.persist(base.join("current")).map_err(|e| e.error)?;
            start(&self.exe)
        };
        if let Err(e) = apply() {
            if let Some(old) = prior {
                let _ = register(&executable(base, &old));
                let _ = fs::write(base.join("current"), old);
            } else {
                let _ = fs::remove_file(base.join("current"));
            }
            return Err(e);
        }
        Ok(())
    }
}
pub fn install(lang: Lang) -> io::Result<bool> {
    let Some(package) = setup::read()? else {
        return Ok(false);
    };
    if rfd::MessageDialog::new()
        .set_title(format!("SpaceLibre ZIP {VERSION}"))
        .set_description(lang.t(Key::Install))
        .set_buttons(rfd::MessageButtons::OkCancel)
        .show()
        == rfd::MessageDialogResult::Ok
    {
        package.stage(&root()?)?.launch(lang, None)?;
    }
    Ok(true)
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
pub struct Updater {
    next: Instant,
    pending: Option<std::sync::mpsc::Receiver<io::Result<Option<Ready>>>>,
}
impl Updater {
    pub fn new() -> Option<Self> {
        installed().then(|| Self {
            next: Instant::now(),
            pending: None,
        })
    }
    pub fn poll(
        &mut self,
        ctx: &eframe::egui::Context,
        idle: bool,
        lang: Lang,
        reopen: Option<&Path>,
    ) -> io::Result<bool> {
        if self.pending.is_none() {
            if self.next > Instant::now() {
                ctx.request_repaint_after(self.next.saturating_duration_since(Instant::now()));
                return Ok(false);
            }
            let (tx, rx) = std::sync::mpsc::channel();
            let wake = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(feed::update());
                wake.request_repaint();
            });
            self.pending = Some(rx);
            self.next = Instant::now() + Duration::from_secs(6 * 3600);
        }
        if idle && let Some(rx) = &self.pending {
            let result = match rx.try_recv() {
                Ok(r) => r,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(invalid()),
                Err(_) => return Ok(false),
            };
            self.pending = None;
            ctx.request_repaint_after(self.next.saturating_duration_since(Instant::now()));
            if let Some(ready) = result? {
                ready.launch(lang, reopen)?;
                return Ok(true);
            }
        }
        Ok(false)
    }
}
