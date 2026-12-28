mod ace;
mod amiga;
mod apple;
mod arc;
mod armor;
mod atr;
pub use atr::AtrLayout;
mod binhex;
mod blocks;
mod cbm;
mod cpt;
mod d64;
mod dms;
mod dos;
mod dos_jar;
mod extended;
mod extraction;
pub use extraction::OutputStage;
mod floppy;
mod formats;
pub mod glb;
mod ha;
mod hyp;
mod ice;
mod images;
mod lynx;
mod lzhuf;
mod lzx;
mod macbinary;
pub mod optical;
mod pack;
mod pack_ice;
mod pna;
mod rpm_data;
mod sit;
mod sq;
mod squeeze;
mod sqz;
mod t64;
mod uc2;
mod volumes;
mod volumes_zip;
mod wim;
mod zip_io;
mod zoo;
mod zpaq;
pub use volumes::same_set;
mod xar;
pub use formats::{FORMATS, Format, Kind, extensions, format, stem, supported};
use sevenz_rust2::{ArchiveReader, Password};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

pub const MAX_FILES: usize = 200_000;
pub const MAX_BYTES: u64 = 64 << 30;

#[derive(Debug)]
pub enum Error {
    Unsafe(String),
    Duplicate(String),
    Limit,
    Password,
    Cancelled,
    Changed,
    Volume(usize),
    Exists,
    Output(OutputStage, io::Error),
    Unsupported,
    SingleFile,
    FlatOnly,
    ArcName(String),
    ZooName(String),
    Uc2Name(String),
    SqName(String),
    SqzName(String),
    HypName(String),
    PackIceRun,
    PrgName(String),
    D64Name(String),
    LynxName(String),
    AmigaName(String),
    AceName(String),
    AppleFork,
    MacFork,
    CptFork,
    AtrName(String),
    HaName(String),
    PrgAddress(String),
    LatinOnly(String),
    MacName(String),
    Other(String),
}
type Result<T> = std::result::Result<T, Error>;

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Other(e.to_string())
    }
}
impl From<zip::result::ZipError> for Error {
    fn from(e: zip::result::ZipError) -> Self {
        use zip::result::ZipError::*;
        match e {
            InvalidPassword | UnsupportedArchive(zip::result::ZipError::PASSWORD_REQUIRED) => {
                Self::Password
            }
            _ => Self::Other(e.to_string()),
        }
    }
}
impl From<sevenz_rust2::Error> for Error {
    fn from(e: sevenz_rust2::Error) -> Self {
        match e {
            sevenz_rust2::Error::PasswordRequired | sevenz_rust2::Error::MaybeBadPassword(_) => {
                Self::Password
            }
            _ => Self::Other(e.to_string()),
        }
    }
}

#[derive(Default)]
pub struct Progress {
    pub cancel: AtomicBool,
    pub bytes: AtomicU64,
    pub total: AtomicU64,
}
impl Progress {
    fn check(&self) -> Result<()> {
        if self.cancel.load(Relaxed) {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
    fn copy(&self, src: &mut dyn Read, dst: &mut dyn Write, expected: u64) -> Result<()> {
        self.copy_with(src, dst, expected, Error::from)
    }
    fn copy_with(
        &self,
        src: &mut dyn Read,
        dst: &mut dyn Write,
        expected: u64,
        output_error: impl Fn(io::Error) -> Error,
    ) -> Result<()> {
        let mut buf = [0; 64 * 1024];
        let mut left = expected;
        loop {
            self.check()?;
            let n = src.read(&mut buf)?;
            if n == 0 {
                break;
            }
            left = left.checked_sub(n as u64).ok_or(Error::Changed)?;
            dst.write_all(&buf[..n]).map_err(&output_error)?;
            self.bytes.fetch_add(n as u64, Relaxed);
        }
        if left != 0 {
            return Err(Error::Changed);
        }
        dst.flush().map_err(output_error)?;
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    pub size: u64,
    pub packed: Option<u64>,
    pub encrypted: bool,
}

#[derive(Debug, Default)]
pub struct Catalog {
    pub mesh: Option<glb::Mesh>,
    /// One-based ZPAQ journal transaction used for both listing and extraction.
    pub snapshot: Option<usize>,
    /// ZPAQ transaction timestamps in archive order, YYYYMMDDhhmmss UTC.
    pub history: Vec<u64>,
    pub volumes: usize,
    pub entries: Vec<Entry>,
    pub size: u64,
    pub packed: u64,
}

/// Interpret both separators on every OS, and reject Windows aliases on all platforms.
/// This validates a relative name only. Callers must check filesystem links separately.
pub fn portable(raw: &str) -> Result<String> {
    let mut parts = Vec::new();
    let normalized = raw.replace('\\', "/");
    for p in normalized.split('/') {
        if p == "." {
            continue;
        }
        let base = p
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end()
            .to_ascii_uppercase();
        let device = matches!(
            base.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || ["COM", "LPT"].iter().any(|prefix| {
            base.strip_prefix(prefix).is_some_and(|n| {
                n.len() == 1 && n.as_bytes()[0].is_ascii_digit() || matches!(n, "¹" | "²" | "³")
            })
        });
        if p.is_empty()
            || p.ends_with([' ', '.'])
            || device
            || p.contains([':', '<', '>', '"', '|', '?', '*'])
            || p.chars().any(char::is_control)
            || parts.len() >= 128
        {
            return Err(Error::Unsafe(raw.into()));
        }
        parts.push(p);
    }
    if parts.is_empty() {
        return Err(Error::Unsafe(raw.into()));
    }
    Ok(parts.join("/"))
}

#[derive(Default)]
struct Index {
    data: Catalog,
    names: HashSet<String>,
}
impl Index {
    fn add(&mut self, mut e: Entry) -> Result<()> {
        if e.dir {
            e.name = e.name.trim_end_matches(['/', '\\']).into();
            if e.name == "." {
                return Ok(());
            }
        }
        e.name = portable(&e.name)?;
        if !self.names.insert(e.name.to_lowercase()) {
            return Err(Error::Duplicate(e.name));
        }
        self.data.size = self.data.size.saturating_add(e.size);
        if self.data.entries.len() >= MAX_FILES || self.data.size > MAX_BYTES {
            return Err(Error::Limit);
        }
        self.data.entries.push(e);
        Ok(())
    }
}

fn seven(file: File, password: &str) -> Result<ArchiveReader<File>> {
    Ok(ArchiveReader::new_with_memory_limit(
        file,
        Password::from(password),
        512 * 1024,
    )?)
}
impl From<rars::Error> for Error {
    fn from(e: rars::Error) -> Self {
        match e.kind() {
            rars::ErrorKind::PasswordRequired | rars::ErrorKind::BadPassword => Self::Password,
            _ => Self::Other(e.to_string()),
        }
    }
}
fn rar_options(password: &str) -> rars::ArchiveReadOptions<'_> {
    rars::ArchiveReadOptions::with_optional_password(
        (!password.is_empty()).then_some(password.as_bytes()),
    )
    .with_max_header_count(MAX_FILES as u64 + 8)
    .with_max_reader_workspace_bytes(512 << 20)
    .with_max_total_output_bytes(MAX_BYTES)
    .with_max_member_output_bytes(MAX_BYTES)
    .with_strict_member_sizes(true)
}
fn rar_entries(
    file: File,
    password: &str,
    progress: &Progress,
    mut visit: impl FnMut(&rars::Archive, usize, Entry) -> Result<()>,
) -> Result<()> {
    let ar = rars::ArchiveReader::read_reader_with_options(file, rar_options(password))?;
    let encoding = ar.detect_legacy_name_encoding();
    for (i, m) in ar.members().enumerate() {
        progress.check()?;
        let raw = m.decoded_name(encoding)?;
        let name = std::str::from_utf8(&raw)
            .map_err(|_| Error::Unsafe(m.meta.name_lossy()))?
            .to_owned();
        let meta = m.meta;
        if meta.is_redirection
            || meta.is_split_before
            || meta.is_split_after
            || meta.file_attr & 0xf000 == 0xa000
        {
            return Err(Error::Unsafe(name));
        }
        visit(
            &ar,
            i,
            Entry {
                name,
                dir: meta.is_directory,
                size: meta.unpacked_size,
                packed: Some(meta.packed_size),
                encrypted: meta.is_encrypted,
            },
        )?;
    }
    Ok(())
}
fn tar_entry<R: Read>(f: &tar::Entry<'_, R>) -> Result<Entry> {
    let kind = f.header().entry_type();
    let path = f.path_bytes();
    let name = std::str::from_utf8(&path)
        .map_err(|_| Error::Unsafe(String::from_utf8_lossy(&path).into()))?
        .to_owned();
    if !kind.is_file() && !kind.is_dir() {
        return Err(Error::Unsafe(name));
    }
    Ok(Entry {
        name,
        dir: kind.is_dir(),
        size: f.size(),
        packed: None,
        encrypted: false,
    })
}

pub fn inspect(path: &Path, password: &str, progress: &Progress) -> Result<Catalog> {
    inspect_snapshot(path, password, None, progress)
}

/// Select a one-based ZPAQ journal snapshot. None opens the latest state.
pub fn inspect_snapshot(
    path: &Path,
    password: &str,
    snapshot: Option<usize>,
    progress: &Progress,
) -> Result<Catalog> {
    let (mut file, logical, parts) = volumes::open(path, progress)?;
    let path = logical.as_path();
    let mut index = Index::default();
    index.data.volumes = parts;
    index.data.packed = file.metadata()?.len();
    let fmt = formats::detect(path, &mut file)?;
    if snapshot.is_some() && (fmt.kind != Kind::Zpaq || snapshot == Some(0)) {
        return Err(Error::Unsupported);
    }
    match fmt.kind {
        Kind::Zip | Kind::ModelZip => {
            let zip = ZipArchive::new(BufReader::new(file))?;
            for i in 0..zip.len() {
                progress.check()?;
                let f = zip.by_index_data(i)?;
                if f.is_symlink() {
                    return Err(Error::Unsafe(f.name()?.into_owned()));
                }
                index.add(Entry {
                    name: f.name()?.into_owned(),
                    dir: f.is_dir(),
                    size: f.size(),
                    packed: Some(f.compressed_size()),
                    encrypted: f.encrypted(),
                })?;
            }
        }
        Kind::Rar if parts == 1 && volumes::rar_path(path) && logical.is_file() => {
            (index.data.volumes, index.data.packed) = volumes::rar(
                path,
                password,
                progress,
                &mut extended::Mode::List(&mut index),
            )?;
        }
        Kind::Rar => rar_entries(file, password, progress, |_, _, e| index.add(e))?,
        Kind::Seven => {
            let reader = seven(file, password)?;
            let ar = reader.archive();
            for (i, f) in ar.files.iter().enumerate() {
                progress.check()?;
                if f.is_anti_item || f.windows_attributes & 0x400 != 0 {
                    return Err(Error::Unsafe(f.name.clone()));
                }
                index.add(Entry {
                    name: f.name.clone(),
                    dir: f.is_directory,
                    size: f.size,
                    packed: None,
                    encrypted: ar.is_file_encrypted(i),
                })?;
            }
        }
        _ => extended::visit(
            file,
            path,
            password,
            fmt,
            progress,
            snapshot,
            &mut extended::Mode::List(&mut index),
        )?,
    }
    Ok(index.data)
}

pub fn create(
    inputs: &[PathBuf],
    dest: &Path,
    level: i64,
    password: &str,
    progress: &Progress,
) -> Result<()> {
    create_inner(
        inputs,
        dest,
        level,
        password,
        None,
        Layout::Normal,
        progress,
    )
    .map(|_| ())
}

/// Save the supplied complete snapshot in a new journal. A previous archive
/// is copied, never modified. Omitted paths remain only in historical versions.
pub fn create_zpaq_journal(
    inputs: &[PathBuf],
    dest: &Path,
    previous: Option<&Path>,
    p: &Progress,
) -> Result<()> {
    if !format(dest).is_some_and(|f| f.kind == Kind::Zpaq) {
        return Err(Error::Unsupported);
    }
    create_inner(inputs, dest, 6, "", None, Layout::Journal(previous), p).map(|_| ())
}

/// Write an ordered .part1.pna, .part2.pna, ... set with native PNA framing.
pub fn create_split_pna(
    inputs: &[PathBuf],
    dest: &Path,
    part_bytes: u64,
    solid: bool,
    p: &Progress,
) -> Result<Vec<PathBuf>> {
    if !format(dest).is_some_and(|f| f.kind == Kind::Pna) || pna::parts::base(dest).is_some() {
        return Err(Error::Unsupported);
    }
    if !(4096..=MAX_BYTES).contains(&part_bytes) {
        return Err(Error::Limit);
    }
    create_inner(
        inputs,
        dest,
        6,
        "",
        Some(Split::Pna(part_bytes)),
        if solid { Layout::Solid } else { Layout::Normal },
        p,
    )
}

/// Compact Pro with explicit .rsrc pairing. Only selected inputs participate.
/// Both forks must be nonempty and share the same source directory.
pub fn create_cpt_forks(
    inputs: &[PathBuf],
    dest: &Path,
    part_bytes: Option<u64>,
    progress: &Progress,
) -> Result<Vec<PathBuf>> {
    if !format(dest).is_some_and(|f| f.kind == Kind::Cpt) {
        return Err(Error::Unsupported);
    }
    if part_bytes.is_some_and(|n| !(4096..=MAX_BYTES).contains(&n)) {
        return Err(Error::Limit);
    }
    create_inner(
        inputs,
        dest,
        0,
        "",
        part_bytes.map(Split::Parts),
        Layout::CptForks,
        progress,
    )
}

/// Force HSC for every nonempty HA file, even when storage would be smaller.
/// Empty files use CPY. Reject any input larger than 16 MiB.
pub fn create_ha_hsc(
    inputs: &[PathBuf],
    dest: &Path,
    part_bytes: Option<u64>,
    progress: &Progress,
) -> Result<Vec<PathBuf>> {
    if !format(dest).is_some_and(|f| f.kind == Kind::Ha) {
        return Err(Error::Unsupported);
    }
    if part_bytes.is_some_and(|n| !(4096..=MAX_BYTES).contains(&n)) {
        return Err(Error::Limit);
    }
    create_inner(
        inputs,
        dest,
        9,
        "",
        part_bytes.map(Split::Parts),
        Layout::Hsc,
        progress,
    )
}

/// Atari DOS 2 data disk, optionally split into numbered slices.
pub fn create_atr(
    inputs: &[PathBuf],
    dest: &Path,
    layout: AtrLayout,
    part_bytes: Option<u64>,
    progress: &Progress,
) -> Result<Vec<PathBuf>> {
    if !format(dest).is_some_and(|f| f.kind == Kind::Atr) {
        return Err(Error::Unsupported);
    }
    if part_bytes.is_some_and(|n| !(4096..=MAX_BYTES).contains(&n)) {
        return Err(Error::Limit);
    }
    create_inner(
        inputs,
        dest,
        6,
        "",
        part_bytes.map(Split::Parts),
        Layout::Atr(layout),
        progress,
    )
}

/// One PNA solid block, optionally split into numbered slices.
pub fn create_solid_pna(
    inputs: &[PathBuf],
    dest: &Path,
    part_bytes: Option<u64>,
    progress: &Progress,
) -> Result<Vec<PathBuf>> {
    if !format(dest).is_some_and(|f| f.kind == Kind::Pna) {
        return Err(Error::Unsupported);
    }
    if part_bytes.is_some_and(|n| !(4096..=MAX_BYTES).contains(&n)) {
        return Err(Error::Limit);
    }
    create_inner(
        inputs,
        dest,
        6,
        "",
        part_bytes.map(Split::Parts),
        Layout::Solid,
        progress,
    )
}

/// Produces native RAR volumes or an ordered set of numbered byte slices.
/// The first returned path is the one to reopen.
pub fn create_volumes(
    inputs: &[PathBuf],
    dest: &Path,
    level: i64,
    password: &str,
    part_bytes: u64,
    progress: &Progress,
) -> Result<Vec<PathBuf>> {
    if !(4096..=MAX_BYTES).contains(&part_bytes) {
        return Err(Error::Limit);
    }
    create_inner(
        inputs,
        dest,
        level,
        password,
        Some(Split::Parts(part_bytes)),
        Layout::Normal,
        progress,
    )
}
/// Produce native PKZIP volumes, choosing ZIP64 automatically for large archives.
pub fn create_split_zip(
    inputs: &[PathBuf],
    dest: &Path,
    level: i64,
    password: &str,
    part_bytes: u64,
    progress: &Progress,
) -> Result<Vec<PathBuf>> {
    if !(65536..=MAX_BYTES).contains(&part_bytes) {
        return Err(Error::Limit);
    }
    if !format(dest).is_some_and(|f| f.kind == Kind::Zip) {
        return Err(Error::Unsupported);
    }
    create_inner(
        inputs,
        dest,
        level,
        password,
        Some(Split::Zip(part_bytes, false)),
        Layout::Normal,
        progress,
    )
}
/// Force ZIP64 end records even when the archive fits classic limits.
pub fn create_split_zip64(
    inputs: &[PathBuf],
    dest: &Path,
    level: i64,
    password: &str,
    part_bytes: u64,
    progress: &Progress,
) -> Result<Vec<PathBuf>> {
    if !(65536..=MAX_BYTES).contains(&part_bytes) {
        return Err(Error::Limit);
    }
    if !format(dest).is_some_and(|f| f.kind == Kind::Zip) {
        return Err(Error::Unsupported);
    }
    create_inner(
        inputs,
        dest,
        level,
        password,
        Some(Split::Zip(part_bytes, true)),
        Layout::Normal,
        progress,
    )
}
#[derive(Clone, Copy)]
enum Split {
    Pna(u64),
    Parts(u64),
    Zip(u64, bool),
}
enum Layout<'a> {
    CptForks,
    Hsc,
    Atr(AtrLayout),
    Normal,
    Solid,
    Journal(Option<&'a Path>),
}
fn create_inner(
    inputs: &[PathBuf],
    dest: &Path,
    level: i64,
    password: &str,
    part_bytes: Option<Split>,
    layout: Layout<'_>,
    progress: &Progress,
) -> Result<Vec<PathBuf>> {
    if dest.try_exists()? {
        return Err(Error::Exists);
    }
    let mut index = Index::default();
    let mut paths = vec![];
    for input in inputs {
        let parent = input
            .parent()
            .ok_or_else(|| Error::Unsafe(input.display().to_string()))?;
        for item in walkdir::WalkDir::new(input)
            .follow_root_links(false)
            .sort_by_file_name()
        {
            progress.check()?;
            let item = item.map_err(io::Error::from)?;
            let p = item.path();
            let name = p
                .strip_prefix(parent)
                .unwrap()
                .to_str()
                .ok_or_else(|| Error::Unsafe(p.display().to_string()))?;
            let meta = fs::symlink_metadata(p)?;
            #[cfg(windows)]
            if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
                return Err(Error::Unsafe(name.into()));
            }
            if (!meta.is_dir() && !meta.is_file()) || (cfg!(unix) && name.contains('\\')) {
                return Err(Error::Unsafe(name.into()));
            }
            index.add(Entry {
                name: name.into(),
                dir: meta.is_dir(),
                size: if meta.is_dir() { 0 } else { meta.len() },
                packed: None,
                encrypted: !password.is_empty(),
            })?;
            paths.push(p.to_owned());
        }
    }
    if paths.is_empty() {
        return Err(Error::Changed);
    }
    progress.total.store(index.data.size, Relaxed);
    let mut tmp = tempfile::NamedTempFile::new_in(dest.parent().unwrap_or(Path::new(".")))?;
    let fmt = format(dest)
        .filter(|f| f.writable() && f.matches(dest))
        .ok_or(Error::Unsupported)?;
    if !fmt.password() && !password.is_empty() {
        return Err(Error::Unsupported);
    }
    if fmt.single() && (paths.len() != 1 || index.data.entries[0].dir) {
        return Err(Error::SingleFile);
    }
    let entries = index.data.entries;
    if fmt.kind == Kind::Arj
        && let Some(e) = entries
            .iter()
            .find(|e| e.name.chars().any(|c| u32::from(c) > 255))
    {
        return Err(Error::LatinOnly(e.name.clone()));
    }
    if let Some(Split::Parts(bytes)) = part_bytes
        && fmt.kind == Kind::Rar
    {
        let builder = pack::rar_builder(&entries, &paths, level, password, progress)?
            .volume_size(Some(usize::try_from(bytes).map_err(|_| Error::Limit)?));
        let paths = builder.write_volumes_to_path(dest, false, &Default::default(), Some(progress));
        if paths.is_err() {
            progress.check()?;
        }
        return Ok(paths?);
    }
    let outcome = if let Layout::Journal(previous) = layout {
        zpaq::journal::write(tmp.as_file_mut(), &entries, &paths, previous, progress)
    } else if matches!(layout, Layout::Solid) {
        pna::write(tmp.as_file_mut(), &entries, &paths, progress, true)
    } else if matches!(layout, Layout::CptForks) {
        cpt::write(tmp.as_file_mut(), &entries, &paths, true, progress)
    } else if matches!(layout, Layout::Hsc) {
        ha::write(tmp.as_file_mut(), &entries, &paths, level, true, progress)
    } else if fmt.kind == Kind::Atr {
        let density = if let Layout::Atr(v) = layout {
            v
        } else {
            AtrLayout::Auto
        };
        atr::write(tmp.as_file_mut(), &entries, &paths, density, progress)
    } else if fmt.kind == Kind::Zip {
        zip_io::write(
            tmp.as_file_mut(),
            &entries,
            &paths,
            level,
            password,
            progress,
        )
    } else {
        pack::write(
            tmp.as_file_mut(),
            fmt,
            &entries,
            &paths,
            level,
            password,
            progress,
        )
    };
    progress.check()?;
    outcome?;
    if fmt.kind == Kind::Swm {
        let limit = if let Some(Split::Parts(n)) = part_bytes {
            n
        } else {
            MAX_BYTES
        };
        return wim::split(tmp.as_file_mut(), dest, limit, progress);
    }
    match part_bytes {
        Some(Split::Pna(bytes)) => {
            return pna::parts::split(tmp.as_file_mut(), dest, bytes, progress);
        }
        Some(Split::Zip(bytes, force)) => {
            return volumes_zip::split(tmp, dest, bytes, progress, force);
        }
        Some(Split::Parts(bytes)) => {
            return volumes::split(tmp.as_file_mut(), dest, bytes, progress);
        }
        None => {}
    }
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(dest)
        .map_err(|e| Error::from(e.error))?;
    Ok(vec![dest.to_path_buf()])
}

pub fn selected(name: &str, selection: &HashSet<String>) -> bool {
    selection.is_empty()
        || selection.contains(name)
        || name
            .match_indices('/')
            .any(|(i, _)| selection.contains(&name[..i]))
}

/// Test reads the same streams as extraction but discards bytes when no destination is supplied.
pub fn unpack(
    path: &Path,
    catalog: &Catalog,
    password: &str,
    selection: &HashSet<String>,
    parent: Option<&Path>,
    progress: &Progress,
) -> Result<Option<PathBuf>> {
    progress.check()?;
    let temp = parent
        .map(tempfile::tempdir_in)
        .transpose()
        .map_err(OutputStage::Prepare.error())?;
    let mut pending: std::collections::HashMap<_, _> = catalog
        .entries
        .iter()
        .filter(|e| selected(&e.name, selection))
        .map(|e| (e.name.as_str(), e))
        .collect();
    if pending.is_empty() && !selection.is_empty() {
        return Err(Error::Changed);
    }
    progress
        .total
        .store(pending.values().map(|e| e.size).sum(), Relaxed);
    let parallel_zip = pending.len() > 1
        && !pending.values().any(|e| e.encrypted)
        && progress.total.load(Relaxed) >= 1 << 20;
    let mut take = |raw: &str, dir: bool, src: &mut dyn Read| -> Result<()> {
        progress.check()?;
        let raw = if dir {
            raw.trim_end_matches(['/', '\\'])
        } else {
            raw
        };
        if dir && raw == "." {
            return Ok(());
        }
        let name = portable(raw)?;
        if !selected(&name, selection) {
            return Ok(());
        }
        let e = pending.remove(name.as_str()).ok_or(Error::Changed)?;
        if e.dir != dir {
            return Err(Error::Changed);
        }
        if let Some(root) = &temp {
            let dest = root.path().join(&e.name);
            if dir {
                extraction::directory(&dest)?
            } else {
                extraction::directory(dest.parent().ok_or(Error::Changed)?)?;
                extraction::file(progress, src, &dest, e.size)?;
            }
        } else if !dir {
            progress.copy(src, &mut io::sink(), e.size)?;
        }
        Ok(())
    };
    let (mut file, logical, parts) = volumes::open(path, progress)?;
    let path = logical.as_path();
    let fmt = formats::detect(path, &mut file)?;
    if catalog.snapshot.is_some() && fmt.kind != Kind::Zpaq {
        return Err(Error::Changed);
    }
    match fmt.kind {
        Kind::Zip | Kind::ModelZip if parallel_zip => {
            zip_io::extract(
                file,
                &mut pending,
                selection,
                temp.as_ref().map(|t| t.path()),
                progress,
            )?;
        }
        Kind::Zip | Kind::ModelZip => {
            let mut zip = ZipArchive::new(BufReader::new(file))?;
            for i in 0..zip.len() {
                progress.check()?;
                let meta = zip.by_index_data(i)?;
                let name = meta.name()?.into_owned();
                let dir = meta.is_dir();
                if meta.is_symlink() {
                    return Err(Error::Unsafe(name));
                }
                if dir && name.trim_end_matches(['/', '\\']) == "." {
                    continue;
                }
                if !selection.is_empty()
                    && !selected(&portable(name.trim_end_matches(['/', '\\']))?, selection)
                {
                    continue;
                }
                let mut f = if meta.encrypted() {
                    zip.by_index_decrypt(i, password.as_bytes())?
                } else {
                    zip.by_index(i)?
                };
                take(&name, dir, &mut f)?;
            }
        }
        Kind::Rar if parts == 1 && volumes::rar_path(path) && logical.is_file() => {
            volumes::rar(
                path,
                password,
                progress,
                &mut extended::Mode::Extract {
                    selection,
                    take: &mut take,
                },
            )?;
        }
        Kind::Rar => rar_entries(file, password, progress, |ar, i, e| {
            if e.dir {
                take(&e.name, true, &mut io::empty())
            } else if selected(&portable(&e.name)?, selection) {
                let mut reader = ar.open_member(i, rar_options(password))?;
                take(&e.name, false, &mut reader)
            } else {
                Ok(())
            }
        })?,
        Kind::Seven => {
            let mut reader = seven(file, password)?;
            let mut result = Ok(());
            reader.for_each_entries(|e, r| {
                result = take(&e.name, e.is_directory, r);
                Ok(result.is_ok())
            })?;
            result?;
        }
        _ => extended::visit(
            file,
            path,
            password,
            fmt,
            progress,
            catalog.snapshot,
            &mut extended::Mode::Extract {
                selection,
                take: &mut take,
            },
        )?,
    }
    if !pending.is_empty() {
        return Err(Error::Changed);
    }
    progress.check()?;
    if let (Some(root), Some(parent)) = (temp, parent) {
        let base = portable(&stem(path)).unwrap_or_else(|_| "archive".into());
        let base = if base.contains('/') { "archive" } else { &base };
        return extraction::publish(root, parent, base, progress, std::thread::sleep).map(Some);
    }
    Ok(None)
}

#[cfg(test)]
mod tests;
