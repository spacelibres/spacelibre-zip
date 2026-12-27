use channel::number as version;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Cursor, Read, Write},
    path::{Path, PathBuf},
    process::Command,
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
    hex_digest(Sha256::digest(bytes).as_slice())
}
fn hex_digest(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in bytes {
        write!(hex, "{byte:02x}").unwrap();
    }
    hex
}
const FILES: &[&str] = &[
    "LICENSE",
    "LGPL-2.1.txt",
    "LZMS-NOTICE.md",
    "VERSION",
    "README.md",
    "docs/README.md",
    "docs/mcp.md",
    "docs/formats.tsv",
    "skills/spacelibre-zip/SKILL.md",
    "skills/spacelibre-zip/agents/openai.yaml",
];
const OPTIONAL: &[&str] = &["docs/install.md", "CJK-OFL.txt", "OFL.txt"];
fn app_files(server: &str) -> impl Iterator<Item = &str> {
    [DESKTOP, server].into_iter().chain(FILES.iter().copied())
}
fn equal_streams(mut old: fs::File, new: &mut impl Read, n: u64) -> io::Result<bool> {
    let mut left = n;
    let (mut a, mut b) = ([0; 32768], [0; 32768]);
    while left > 0 {
        let k = left.min(a.len() as u64) as usize;
        old.read_exact(&mut a[..k])?;
        new.read_exact(&mut b[..k])?;
        if a[..k] != b[..k] {
            return Ok(false);
        }
        left -= k as u64;
    }
    Ok(new.read(&mut b)? == 0 && old.read(&mut a)? == 0)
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
        let extra = OPTIONAL
            .iter()
            .copied()
            .filter(|&name| zip.file_names().any(|s| s.is_ok_and(|file| file == name)))
            .collect::<Vec<_>>();
        let active = fs::read_to_string(base.join("current"))
            .ok()
            .filter(|s| version(s).is_ok() && *s != self.version)
            .map(|v| base.join(format!("v{v}")).join(BIN_DIR));
        for name in app_files(&server).chain(extra) {
            let mut file = zip.by_name(name)?;
            let size = file.size();
            if size == 0 || size > remaining || !file.is_file() || file.is_symlink() {
                return Err(invalid());
            }
            remaining -= size;
            let dest = bin.join(name);
            fs::create_dir_all(dest.parent().unwrap())?;
            // Link only identical regular files from the current version. Never
            // truncate or chmod a linked file. Copy normally on unsupported volumes.
            if let Some(old) = active.as_ref().map(|dir| dir.join(name))
                && old
                    .symlink_metadata()
                    .is_ok_and(|m| m.is_file() && m.len() == size)
                && let Ok(existing) = fs::File::open(&old)
            {
                let equal = equal_streams(existing, &mut file, size).unwrap_or(false);
                if equal && fs::hard_link(&old, &dest).is_ok() {
                    files.push(Path::new(BIN_DIR).join(name));
                    continue;
                }
                drop(file);
                file = zip.by_name(name)?;
            }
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
        if fs::read_to_string(bin.join("VERSION"))?.trim() != self.version {
            return Err(invalid());
        }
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
