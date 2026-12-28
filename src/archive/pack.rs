use super::{
    extended::{codec, container, other},
    *,
};
use std::io::BufWriter;
use stuffr::{EntryKind, EntryMeta, Sink};

pub(super) struct Input<'a> {
    file: File,
    left: u64,
    progress: &'a Progress,
}
impl Input<'_> {
    // Retry an incompressible member without resolving its path again or
    // charging its size twice. Only a complete first pass may retry.
    pub(super) fn retry_stored(&mut self) -> Result<&mut File> {
        if self.left != 0 {
            return Err(Error::Changed);
        }
        io::Seek::rewind(&mut self.file)?;
        Ok(&mut self.file)
    }
}
impl Read for Input<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.progress.cancel.load(Relaxed) {
            return Err(io::Error::other("Cancelled"));
        }
        let n = self.file.read(buf)?;
        if n == 0 && !buf.is_empty() && self.left > 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.left = self
            .left
            .checked_sub(n as u64)
            .ok_or_else(|| io::Error::other("File size changed"))?;
        self.progress.bytes.fetch_add(n as u64, Relaxed);
        Ok(n)
    }
}
pub(super) fn input<'a>(path: &Path, e: &Entry, p: &'a Progress) -> Result<Input<'a>> {
    let file = File::open(path)?;
    if file.metadata()?.len() != e.size {
        return Err(Error::Changed);
    }
    Ok(Input {
        file,
        left: e.size,
        progress: p,
    })
}

impl rars::WriteProgress for Progress {
    fn is_cancelled(&self) -> bool {
        self.cancel.load(Relaxed)
    }
    fn report(&self, event: rars::WriteProgressEvent<'_>) {
        if let rars::WriteProgressEvent::Advanced {
            completed_bytes, ..
        } = event
        {
            self.bytes
                .fetch_max(completed_bytes.min(self.total.load(Relaxed)), Relaxed);
        }
    }
}

pub(super) fn write(
    out: &mut File,
    fmt: Format,
    entries: &[Entry],
    paths: &[PathBuf],
    level: i64,
    password: &str,
    p: &Progress,
) -> Result<()> {
    if fmt.codec == Some("gzip") {
        let send = |dst: &mut dyn Write| -> Result<()> {
            if fmt.kind == Kind::Stream {
                p.copy(&mut File::open(&paths[0])?, dst, entries[0].size)
            } else {
                archive_data(dst, fmt.kind, entries, paths, p)
            }
        };
        let mut dest = BufWriter::new(out);
        match level {
            9 => {
                // Keep Zopfli opt-in. Bound each expensive optimization pass
                // independently of the size of the enclosing TAR or CPIO.
                let mut encoder = zopfli::GzipEncoder::new(
                    zopfli::Options::default(),
                    zopfli::BlockType::Dynamic,
                    &mut dest,
                )?;
                {
                    let mut blocks = BufWriter::with_capacity(256 << 10, &mut encoder);
                    send(&mut blocks)?;
                    blocks.flush()?;
                }
                p.check()?;
                encoder.finish()?;
            }
            0..=8 => {
                let mut encoder = flate2::write::GzEncoder::new(
                    &mut dest,
                    flate2::Compression::new(level as u32),
                );
                send(&mut encoder)?;
                encoder.finish()?;
            }
            _ => return Err(Error::Unsupported),
        }
        dest.flush()?;
        return Ok(());
    }
    if let Some(id) = fmt.codec.filter(|id| blocks::handles(id)) {
        return blocks::write(out, id, fmt.kind, entries, paths, p);
    }
    match fmt.kind {
        Kind::Wim | Kind::Swm | Kind::Esd | Kind::Squash | Kind::Cram => {
            images::write(out, fmt.kind, entries, paths, p)?
        }
        Kind::Xar => xar::write(out, entries, paths, p)?,
        Kind::Arc => arc::write(out, entries, paths, level, p)?,
        Kind::Zoo => zoo::write(out, entries, paths, level, p)?,
        Kind::Uc2 => uc2::write(out, entries, paths, p)?,
        Kind::Sqz => sqz::write(out, entries, paths, p)?,
        Kind::Hyp => hyp::write(out, entries, paths, p)?,
        Kind::Ice => ice::write(out, &entries[0], &paths[0], p)?,
        Kind::PackIce => pack_ice::write(out, &entries[0], &paths[0], p)?,
        Kind::Sq => sq::write(out, &entries[0], &paths[0], p)?,
        Kind::T64 => t64::write(out, entries, paths, p)?,
        Kind::D64 => d64::write(out, entries, paths, p)?,
        Kind::Lynx => lynx::write(out, entries, paths, p)?,
        Kind::Ace => ace::write(out, entries, paths, level, p)?,
        Kind::Rpm => rpm_data::write(out, entries, paths, level, p)?,
        Kind::Adf | Kind::Hdf | Kind::Dms => amiga::write(out, entries, paths, fmt.kind, level, p)?,
        Kind::Lzx => lzx::write(out, entries, paths, level, p)?,
        Kind::Ha => ha::write(out, entries, paths, level, false, p)?,
        Kind::Pna => pna::write(out, entries, paths, p, false)?,
        Kind::Sit => sit::write(out, entries, paths, p)?,
        Kind::Cpt => cpt::write(out, entries, paths, false, p)?,
        Kind::MacBinary => macbinary::write(out, entries, paths, p)?,
        Kind::AppleSingle | Kind::AppleDouble => {
            apple::write(out, entries, paths, fmt.kind == Kind::AppleDouble, p)?
        }
        Kind::BinHex => binhex::write(out, entries, paths, p)?,
        Kind::Fat | Kind::Msa | Kind::Imd | Kind::D88 | Kind::Td0 | Kind::Cqm | Kind::Edsk => {
            floppy::write(out, fmt, entries, paths, level, p)?
        }
        Kind::Zpaq => zpaq::write(out, entries, paths, p)?,
        Kind::Seven => {
            use sevenz_rust2::{
                ArchiveEntry, ArchiveWriter, EncoderMethod,
                encoder_options::{AesEncoderOptions, Lzma2Options},
            };
            let mut ar = ArchiveWriter::new(out)?;
            let mut coders = vec![];
            if !password.is_empty() {
                coders.push(AesEncoderOptions::new(password.into()).into());
            }
            coders.push(if level == 0 {
                EncoderMethod::COPY.into()
            } else {
                Lzma2Options::from_level(level as u32).into()
            });
            ar.set_content_methods(coders);
            for (e, path) in entries.iter().zip(paths) {
                p.check()?;
                let source = if e.dir {
                    None
                } else {
                    Some(input(path, e, p)?)
                };
                ar.push_archive_entry(ArchiveEntry::from_path(path, e.name.clone()), source)?;
            }
            ar.finish()?;
        }
        Kind::Rar => {
            let ar = rar_builder(entries, paths, level, password, p)?;
            ar.write_to(out, &Default::default(), Some(p))?;
        }
        Kind::Cab => {
            let mut builder = cab::CabinetBuilder::new();
            let folder = builder.add_folder(cab::CompressionType::MsZip);
            if entries.len() > 65535 || p.total.load(Relaxed) > 0x7fff_0000 {
                return Err(Error::Limit);
            }
            for (i, e) in entries.iter().enumerate() {
                if e.dir {
                    if !entries
                        .get(i + 1)
                        .is_some_and(|n| n.name.starts_with(&format!("{}/", e.name)))
                    {
                        return Err(Error::Unsafe(e.name.clone()));
                    }
                } else {
                    folder.add_file(e.name.replace('/', "\\"));
                }
            }
            let mut cab = builder.build(out)?;
            for (e, path) in entries.iter().zip(paths).filter(|(e, _)| !e.dir) {
                let mut member = cab.next_file()?.ok_or(Error::Changed)?;
                p.copy(&mut File::open(path)?, &mut member, e.size)?;
            }
            cab.finish()?;
        }
        Kind::Iso | Kind::Udf => disc(out, fmt.kind, entries, paths, p)?,
        Kind::Uue | Kind::Xxe => armor::encode(
            out,
            fmt.kind,
            &entries[0],
            input(&paths[0], &entries[0], p)?,
        )?,
        _ => {
            let dest = Box::new(BufWriter::new(out.try_clone()?));
            let sink: Box<dyn Sink> = match fmt.codec {
                Some(id) => codec(id)?.encoder(dest, &Default::default())?,
                None => stuffr::PlainSink::new(dest),
            };
            match fmt.kind {
                Kind::Stream => {
                    let mut sink = sink;
                    p.copy(&mut File::open(&paths[0])?, &mut sink, entries[0].size)?;
                    sink.finish()?;
                }
                Kind::Ar => {
                    let mut ar = ar::Builder::new(sink);
                    for (e, path) in entries.iter().zip(paths) {
                        if e.dir {
                            return Err(Error::FlatOnly);
                        }
                        if e.size > 9_999_999_999 {
                            return Err(Error::Limit);
                        }
                        let mut header = ar::Header::new(e.name.as_bytes().to_vec(), e.size);
                        header.set_mode(0o100644);
                        ar.append(&header, input(path, e, p)?)?;
                    }
                    ar.into_inner()?.finish()?;
                }
                Kind::Cpio | Kind::Tar => {
                    let mut sink = sink;
                    archive_data(&mut sink, fmt.kind, entries, paths, p)?;
                    sink.finish()?;
                }
                _ => {
                    let mut ar = container(fmt.kind)?.create(sink, &Default::default())?;
                    for (e, path) in entries.iter().zip(paths) {
                        p.check()?;

                        if matches!(fmt.kind, Kind::Arj | Kind::Lha) && e.size > 256 << 20 {
                            return Err(Error::Limit);
                        }

                        let m = EntryMeta {
                            name: e.name.clone(),
                            size: Some(e.size),
                            kind: if e.dir {
                                EntryKind::Dir
                            } else {
                                EntryKind::File
                            },
                            ..Default::default()
                        };
                        if e.dir {
                            ar.add(&m, &mut io::empty())?
                        } else {
                            ar.add(&m, &mut input(path, e, p)?)?
                        }
                    }
                    let mut sink = ar.finish()?;
                    // LHA's optional end marker is expected by some external readers.
                    if fmt.kind == Kind::Lha {
                        sink.write_all(&[0])?;
                    }
                    sink.finish()?;
                }
            }
        }
    }
    Ok(())
}

fn disc(
    out: &mut File,
    kind: Kind,
    entries: &[Entry],
    paths: &[PathBuf],
    p: &Progress,
) -> Result<()> {
    use libmkiso::{FilenamePolicy, IsoOptions, write_iso9660_with_options, write_udf};
    // Both optical writers require a directory. Only stage the validated input set.
    let stage = tempfile::tempdir()?;
    let root = stage.path().join("source");
    fs::create_dir(&root)?;
    for (e, path) in entries.iter().zip(paths) {
        p.check()?;
        let dest = root.join(&e.name);
        if e.dir {
            fs::create_dir(&dest)?
        } else {
            p.copy(
                &mut File::open(path)?,
                &mut File::create_new(&dest)?,
                e.size,
            )?;
        }
    }
    let image = stage.path().join("image");
    if kind == Kind::Udf {
        write_udf(&root, &image).map_err(other)?;
    } else {
        let opts = IsoOptions {
            joliet: true,
            filename_policy: FilenamePolicy::Mangle,
            ..Default::default()
        };
        write_iso9660_with_options(&root, &image, &opts).map_err(other)?;
    }
    p.check()?;
    io::copy(&mut File::open(image)?, out)?;
    Ok(())
}

pub(super) fn rar_builder(
    entries: &[Entry],
    paths: &[PathBuf],
    level: i64,
    password: &str,
    p: &Progress,
) -> Result<rars::Builder> {
    let mut ar = rars::Builder::new(rars::ArchiveVersion::Rar50)
        .store(level == 0)
        .compression_level(Some(match level {
            0 => 0,
            1 => 1,
            9 => 5,
            _ => 3,
        }));
    if !password.is_empty() {
        ar = ar.password(Some(password.as_bytes().to_vec()));
    }
    for (e, path) in entries.iter().zip(paths) {
        p.check()?;
        if e.dir {
            ar.add_directory(e.name.as_bytes().to_vec(), None, None)?;
        } else {
            ar.add_path(path, e.name.as_bytes())?;
        }
    }
    Ok(ar)
}
pub(super) fn archive_data(
    mut sink: impl Write,
    kind: Kind,
    entries: &[Entry],
    paths: &[PathBuf],
    p: &Progress,
) -> Result<()> {
    match kind {
        Kind::Cpio => {
            for (i, (e, path)) in entries.iter().zip(paths).enumerate() {
                p.check()?;
                if e.name == "TRAILER!!!" {
                    return Err(Error::Unsafe(e.name.clone()));
                }
                let size = u32::try_from(e.size).map_err(|_| Error::Limit)?;
                let mut w = cpio::newc::Builder::new(&e.name)
                    .ino(i as u32 + 1)
                    .mode(if e.dir { 0o040755 } else { 0o100644 })
                    .write(&mut sink, size);
                if !e.dir {
                    io::copy(&mut input(path, e, p)?, &mut w)?;
                }
                w.finish()?;
            }
            cpio::newc::trailer(sink)?.flush()?;
        }
        Kind::Tar => {
            let mut ar = tar::Builder::new(sink);
            for (e, path) in entries.iter().zip(paths) {
                p.check()?;
                if e.dir {
                    ar.append_dir(&e.name, path)?;
                } else {
                    let mut data = input(path, e, p)?;
                    let mut header = tar::Header::new_gnu();
                    header.set_metadata(&data.file.metadata()?);
                    ar.append_data(&mut header, &e.name, &mut data)?;
                }
            }
            ar.into_inner()?.flush()?;
        }

        _ => return Err(Error::Unsupported),
    }
    Ok(())
}
