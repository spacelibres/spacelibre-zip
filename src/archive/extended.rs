use super::*;
use libmkiso::{iso9660, udf};
use std::io::{Seek, SeekFrom};
use stuffr::{EntryKind, FormatId, Source};

pub(super) fn other(e: impl std::fmt::Display) -> Error {
    Error::Other(e.to_string())
}
impl From<stuffr::Error> for Error {
    fn from(e: stuffr::Error) -> Self {
        other(e)
    }
}

type Receiver<'a> = dyn FnMut(&str, bool, &mut dyn Read) -> Result<()> + 'a;
pub(super) enum Mode<'a> {
    List(&'a mut Index),
    Extract {
        selection: &'a HashSet<String>,
        take: &'a mut Receiver<'a>,
    },
}
impl Mode<'_> {
    pub(super) fn wants(&self, name: &str) -> Result<bool> {
        match self {
            Self::List(_) => Ok(false),
            Self::Extract { selection, .. } => Ok(selected(&portable(name)?, selection)),
        }
    }
    pub(super) fn entry(&mut self, e: Entry, read: &mut dyn Read) -> Result<()> {
        match self {
            Self::List(index) => index.add(e),
            Self::Extract { take, .. } => take(&e.name, e.dir, read),
        }
    }
}
pub(super) fn container(kind: Kind) -> Result<&'static dyn stuffr::Container> {
    let id = match kind {
        Kind::Lha => "lha",
        Kind::Arj => "arj",
        Kind::Ar => "ar",
        Kind::Arc => "arc",
        Kind::Zoo => "zoo",
        _ => return Err(Error::Unsupported),
    };
    stuffr::registry()
        .container(FormatId::new(id))
        .map(AsRef::as_ref)
        .ok_or(Error::Unsupported)
}
pub(super) fn codec(id: &'static str) -> Result<&'static dyn stuffr::Codec> {
    stuffr::registry()
        .codec(FormatId::new(id))
        .map(AsRef::as_ref)
        .ok_or(Error::Unsupported)
}

// Limit the outer stream too, including discarded members, padding and trailing data.
struct Bounded {
    inner: Box<dyn Source>,
    left: u64,
}
impl Read for Bounded {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.left = self
            .left
            .checked_sub(n as u64)
            .ok_or_else(|| io::Error::other("Decoded stream exceeds limit"))?;
        Ok(n)
    }
}
impl Source for Bounded {
    fn caps(&self) -> stuffr::SourceCaps {
        stuffr::SourceCaps {
            seekable: false,
            len: None,
        }
    }
    fn as_seek(&mut self) -> Option<&mut dyn stuffr::SeekRead> {
        None
    }
}
fn source(file: File, fmt: Format) -> Result<Box<dyn Source>> {
    let raw = Box::new(stuffr::FileSource::from_file(file)?);
    let Some(id) = fmt.codec else { return Ok(raw) };
    let inner = codec(id)?.decoder(
        raw,
        &stuffr::DecodeOpts {
            memory_limit: Some(512 << 20),
            ..Default::default()
        },
    )?;
    Ok(Box::new(Bounded {
        inner,
        left: MAX_BYTES + (512 << 20),
    }))
}
pub(super) fn measure(reader: &mut dyn Read, p: &Progress) -> Result<u64> {
    let mut n = 0u64;
    let mut buf = [0; 65536];
    loop {
        p.check()?;
        let read = reader.read(&mut buf)?;
        if read == 0 {
            return Ok(n);
        }
        n += read as u64;
        if n > MAX_BYTES {
            return Err(Error::Limit);
        }
    }
}
pub(super) fn visit(
    file: File,
    path: &Path,
    password: &str,
    fmt: Format,
    p: &Progress,
    snapshot: Option<usize>,
    mode: &mut Mode<'_>,
) -> Result<()> {
    p.check()?;
    if let Some(id) = fmt.codec.filter(|id| blocks::handles(id)) {
        return blocks::visit(file, id, fmt.kind, path, p, mode);
    }
    match fmt.kind {
        Kind::Wim | Kind::Swm | Kind::Esd => wim::visit(file, p, mode)?,
        Kind::Squash | Kind::Cram => images::visit(file, fmt.kind, p, mode)?,
        Kind::Glb => glb::visit(file, p, mode)?,
        Kind::Xar => xar::visit(file, p, mode)?,
        Kind::Pna => pna::visit(file, p, mode)?,
        Kind::Sit => sit::visit(file, p, mode)?,
        Kind::Cpt => cpt::visit(file, p, mode)?,
        Kind::MacBinary => macbinary::visit(file, mode)?,
        Kind::AppleSingle | Kind::AppleDouble => {
            apple::visit(file, path, fmt.kind == Kind::AppleDouble, p, mode)?
        }
        Kind::BinHex => binhex::visit(file, p, mode)?,
        Kind::Sq => sq::visit(file, p, mode)?,
        Kind::T64 => t64::visit(file, p, mode)?,
        Kind::D64 => d64::visit(file, p, mode)?,
        Kind::Lynx => lynx::visit(file, p, mode)?,
        Kind::Atr => atr::visit(file, p, mode)?,
        Kind::Lzx => lzx::visit(file, p, mode)?,
        Kind::Ha => ha::visit(file, p, mode)?,
        Kind::DosJar => dos_jar::visit(file, p, mode)?,
        Kind::Uc2 => uc2::visit(file, p, mode)?,
        Kind::Sqz => sqz::visit(file, p, mode)?,
        Kind::Hyp => hyp::visit(file, p, mode)?,
        Kind::Ice => ice::visit(file, path, p, mode)?,
        Kind::PackIce => pack_ice::visit(file, path, p, mode)?,
        Kind::Zpaq => zpaq::visit(file, p, mode, snapshot)?,
        Kind::Rpm | Kind::SourceRpm => {
            let mut file = file;
            let mut payload = fmt;
            let (codec, root) = rpm_payload(&mut file, p)?;
            payload.codec = codec;
            cpio_entries(source(file, payload)?, p, mode, root.as_deref())?;
        }

        Kind::Adf | Kind::Hdf => legacy(file, path, password, p, mode)?,
        Kind::Ace => ace::visit(file, path, password, p, mode)?,
        Kind::Dms => dms::visit(file, path, password, p, mode)?,
        Kind::Fat | Kind::Msa | Kind::Imd | Kind::D88 | Kind::Td0 | Kind::Cqm | Kind::Edsk => {
            if let Some(disk) = floppy::decode(file, fmt.kind, p, mode)? {
                legacy(disk, &path.with_extension("img"), password, p, mode)?;
            }
        }
        Kind::Cab => {
            let mut cabinet = cab::Cabinet::new(BufReader::new(file))?;
            let entries: Vec<_> = cabinet
                .folder_entries()
                .flat_map(|f| f.file_entries())
                .map(|f| Entry {
                    name: f.name().to_string(),
                    dir: false,
                    size: f.uncompressed_size() as u64,
                    packed: None,
                    encrypted: false,
                })
                .collect();
            for e in entries {
                p.check()?;
                if mode.wants(&e.name)? {
                    let mut reader = cabinet.read_file(&e.name)?;
                    mode.entry(e, &mut reader)?;
                } else {
                    mode.entry(e, &mut io::empty())?;
                }
            }
        }
        Kind::Tar | Kind::Cpio | Kind::Stream => {
            let packed = file.metadata()?.len();
            read_data(source(file, fmt)?, fmt.kind, packed, path, p, mode)?;
        }
        Kind::Iso | Kind::Udf => optical(file, fmt.kind, p, mode)?,
        Kind::Uue | Kind::Xxe => {
            let (e, mut reader) = armor::decode(file, fmt.kind, p)?;
            mode.entry(e, &mut reader)?;
        }
        _ => {
            let backend = container(fmt.kind)?;
            let resolved = stuffr::resolve(
                source(file, fmt)?,
                backend.id(),
                backend.caps(),
                &stuffr::StreamPolicy::ForwardOnly,
            )?;
            let mut ar = backend.open(
                resolved,
                &stuffr::OpenOpts {
                    memory_limit: Some(256 << 20),
                    ..Default::default()
                },
            )?;
            while let Some(mut member) = ar.next_entry()? {
                p.check()?;
                let meta = member.meta();
                let dir = match meta.kind {
                    EntryKind::Dir => true,
                    EntryKind::File => false,
                    _ => return Err(Error::Unsafe(meta.name.clone())),
                };
                let e = Entry {
                    // stuffr escapes non-ASCII bytes and literal percent signs in LHA.
                    // Decode once, retaining a lossless escaped name for older codepages.
                    name: if fmt.kind == Kind::Lha {
                        percent_encoding::percent_decode_str(&meta.name)
                            .decode_utf8()
                            .map(|s| s.into_owned())
                            .unwrap_or_else(|_| meta.name.clone())
                    } else {
                        meta.name.clone()
                    },
                    size: if dir {
                        0
                    } else {
                        meta.size.ok_or(Error::Changed)?
                    },
                    packed: meta.compressed_size,
                    dir,
                    encrypted: false,
                };
                mode.entry(e, member.reader())?;
            }
        }
    }
    Ok(())
}

struct Disc(File, u64);
impl libmkiso::ReadAt for Disc {
    fn len(&self) -> u64 {
        self.1
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        #[cfg(windows)]
        {
            std::os::windows::fs::FileExt::seek_read(&self.0, buf, offset)
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::FileExt::read_at(&self.0, buf, offset)
        }
    }
}
fn optical(file: File, kind: Kind, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    let mut handle = |e: Entry, extract: &mut dyn FnMut(&mut File) -> Result<u64>| -> Result<()> {
        p.check()?;
        // libmkiso writes to a sink. Stage one selected file, never the whole image.
        if !e.dir && mode.wants(&e.name)? {
            if e.size > MAX_BYTES {
                return Err(Error::Limit);
            }
            let mut entry = tempfile::tempfile()?;
            if extract(&mut entry)? != e.size {
                return Err(Error::Changed);
            }
            entry.seek(SeekFrom::Start(0))?;
            mode.entry(e, &mut entry)
        } else {
            mode.entry(e, &mut io::empty())
        }
    };
    if kind == Kind::Iso {
        let mut reader = iso9660::IsoReader::open_with_options(
            file,
            iso9660::ReadOptions {
                namespace: iso9660::Namespace::PreferRockRidge,
                ..Default::default()
            },
        )
        .map_err(other)?;
        for i in 0..reader.entries().len() {
            let m = &reader.entries()[i];
            if m.link_target.is_some() {
                return Err(Error::Unsafe(m.name.clone()));
            }
            let e = Entry {
                name: m.name.clone(),
                dir: m.directory,
                size: m.size,
                packed: None,
                encrypted: false,
            };
            handle(e, &mut |w| reader.extract(i, w).map_err(other))?;
        }
    } else {
        let len = file.metadata()?.len();
        let reader =
            udf::UdfReader::open_source(Disc(file, len), udf::Limits::default()).map_err(other)?;
        for (i, m) in reader.entries().iter().enumerate() {
            if !matches!(m.kind, udf::EntryKind::File | udf::EntryKind::Directory) {
                return Err(Error::Unsafe(m.name.clone()));
            }
            let e = Entry {
                name: m.name.clone(),
                dir: m.directory,
                size: m.size,
                packed: None,
                encrypted: false,
            };
            handle(e, &mut |w| reader.extract(i, w).map_err(other))?;
        }
    }
    Ok(())
}

pub(super) fn legacy(
    file: File,
    path: &Path,
    password: &str,
    p: &Progress,
    mode: &mut Mode<'_>,
) -> Result<()> {
    use unarc_rs::unified::{ArchiveEntryKind, ArchiveFormat, ArchiveOptions};
    // These decoders buffer an entry. Cap both input and per-member allocation.
    const LIMIT: u64 = 256 << 20;
    if file.metadata()?.len() > LIMIT {
        return Err(Error::Limit);
    }
    let mut opts = ArchiveOptions::new()
        .with_verify_crc(true)
        .with_max_entry_size(Some(LIMIT))
        .with_max_total_size(Some(MAX_BYTES));
    if !password.is_empty() {
        opts = opts.with_password(password)
    }
    let kind = ArchiveFormat::from_path(path).ok_or(Error::Unsupported)?;
    let mut ar = kind
        .open_with_options(BufReader::new(file), opts.clone())
        .map_err(other)?;
    ar.set_single_file_name(stem(path));
    while let Some(member) = ar.next_entry().map_err(other)? {
        p.check()?;
        let dir = match member.kind() {
            ArchiveEntryKind::File => false,
            ArchiveEntryKind::Directory => true,
            _ => return Err(Error::Unsafe(member.name().to_owned())),
        };
        let mut e = Entry {
            name: member.name().to_owned(),
            dir,
            size: member.original_size(),
            packed: Some(member.compressed_size()),
            encrypted: member.is_encrypted(),
        };
        if e.size > LIMIT {
            return Err(Error::Limit);
        }
        if !dir && (mode.wants(&e.name)? || e.size == 0 && !e.encrypted) {
            let bytes = ar.read(&member).map_err(other)?;
            if e.size == 0 {
                e.size = bytes.len() as u64;
            }
            mode.entry(e, &mut bytes.as_slice())?;
        } else {
            if matches!(mode, Mode::List(_)) {
                ar.skip(&member).map_err(other)?;
            } else {
                ar.skip_with_options(&member, &opts).map_err(other)?;
            }
            mode.entry(e, &mut io::empty())?;
        }
    }
    Ok(())
}

// RPM v4 lead, 8-byte-aligned signature header, then the main header.
// Never execute scripts. Data packages also verify header and payload digests.
fn rpm_payload(file: &mut File, p: &Progress) -> Result<(Option<&'static str>, Option<String>)> {
    let mut lead = [0u8; 96];
    file.read_exact(&mut lead)?;
    if !lead.starts_with(b"\xed\xab\xee\xdb") {
        return Err(Error::Unsupported);
    }
    for signature in [true, false] {
        let mut h = [0u8; 16];
        file.read_exact(&mut h)?;
        if !h.starts_with(b"\x8e\xad\xe8\x01") {
            return Err(Error::Unsupported);
        }
        let tags = u32::from_be_bytes(h[8..12].try_into().unwrap()) as u64;
        let bytes = u32::from_be_bytes(h[12..].try_into().unwrap()) as u64;
        let mut len = tags * 16 + bytes;
        if signature {
            len = len.next_multiple_of(8);
        }
        if file.seek(SeekFrom::Current(len as i64))? > file.metadata()?.len() {
            return Err(Error::Changed);
        }
    }
    let root = rpm_data::root(file, &lead, p)?;
    let mut magic = [0; 6];
    file.read_exact(&mut magic)?;
    file.seek(SeekFrom::Current(-6))?;
    Ok((
        match &magic {
            b"070701" | b"070702" => None,
            [0x1f, 0x8b, ..] => Some("gzip"),
            [0xfd, 0x37, 0x7a, 0x58, 0x5a, 0] => Some("xz"),
            [0x28, 0xb5, 0x2f, 0xfd, ..] => Some("zstd"),
            [b'B', b'Z', b'h', ..] => Some("bzip2"),
            _ => return Err(Error::Unsupported),
        },
        root,
    ))
}

struct CheckedMember<R> {
    reader: R,
    sum: Option<u32>,
    bytes: u64,
}
impl<R: Read> Read for CheckedMember<R> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let n = self.reader.read(b)?;
        self.bytes += n as u64;
        if let Some(sum) = &mut self.sum {
            *sum = b[..n]
                .iter()
                .fold(*sum, |acc, &v| acc.wrapping_add(v as u32));
        }
        Ok(n)
    }
}
fn cpio_entries(
    source: impl Read,
    p: &Progress,
    mode: &mut Mode<'_>,
    root: Option<&str>,
) -> Result<()> {
    let mut stream = BufReader::new(source);
    loop {
        p.check()?;
        // Bound names before the parser allocates them, even in a compressed stream.
        let mut header = [0u8; 110];
        stream.read_exact(&mut header)?;
        let len = std::str::from_utf8(&header[94..102])
            .ok()
            .and_then(|v| u32::from_str_radix(v, 16).ok())
            .ok_or(Error::Changed)?;
        if len > 65536 {
            return Err(Error::Limit);
        }
        let mut reader = cpio::newc::Reader::new(header.as_slice().chain(&mut stream))?;
        let m = reader.entry();
        if m.is_trailer() {
            if m.file_size() != 0 {
                return Err(Error::Changed);
            }
            reader.finish()?;
            measure(&mut stream, p)?;
            return Ok(());
        }
        let dir = match m.mode() & 0o170000 {
            0o040000 if m.file_size() == 0 => true,
            0o100000 | 0 if m.nlink() <= 1 => false,
            _ => return Err(Error::Unsafe(m.name().to_owned())),
        };
        let size = m.file_size() as u64;
        let checksum = m.checksum();
        let name = if let Some(prefix) = root {
            let path = m.name().strip_prefix("./").unwrap_or(m.name());
            portable(path.strip_prefix(prefix).ok_or(Error::Changed)?)?
        } else {
            m.name().to_owned()
        };
        let e = Entry {
            name,
            dir,
            size,
            packed: None,
            encrypted: false,
        };
        let mut checked = CheckedMember {
            reader: &mut reader,
            sum: checksum.map(|_| 0),
            bytes: 0,
        };
        mode.entry(e, &mut checked)?;
        measure(&mut checked, p)?;
        if checked.bytes != size || checked.sum != checksum {
            return Err(Error::Changed);
        }
        reader.finish()?;
    }
}
pub(super) fn read_data(
    reader: impl Read,
    kind: Kind,
    packed: u64,
    path: &Path,
    p: &Progress,
    mode: &mut Mode<'_>,
) -> Result<()> {
    match kind {
        Kind::Cpio => cpio_entries(reader, p, mode, None)?,
        Kind::Tar => {
            let mut tar = tar::Archive::new(reader);
            for item in tar.entries()? {
                p.check()?;
                let mut member = item?;
                mode.entry(tar_entry(&member)?, &mut member)?;
            }
            // Force the decoder to finish and check trailers even after the TAR end marker.
            measure(&mut tar.into_inner(), p)?;
        }
        Kind::Stream => {
            let mut reader = reader;
            let size = if matches!(mode, Mode::List(_)) {
                measure(&mut reader, p)?
            } else {
                0
            };
            let name = stem(path);
            mode.entry(
                Entry {
                    name,
                    dir: false,
                    size,
                    packed: Some(packed),
                    encrypted: false,
                },
                &mut reader,
            )?;
        }

        _ => return Err(Error::Unsupported),
    }
    Ok(())
}
