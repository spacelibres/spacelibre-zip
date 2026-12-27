//! ZIP workers share a bounded batch, never the full uncompressed archive.
use super::*;
use std::{
    io::{Seek, SeekFrom},
    sync::{Arc, Mutex},
    thread,
};
use zip::write::{PreparedZipFile, ZipFileBuilder};

enum Pending {
    Compressed(PreparedZipFile),
    Store(File, SimpleFileOptions),
}

fn concurrency() -> usize {
    thread::available_parallelism()
        .map_or(1, usize::from)
        .min(6)
}
fn options(path: &Path, e: &Entry) -> Result<SimpleFileOptions> {
    let mut opt = SimpleFileOptions::default().large_file(e.size >= 0xffff_ffff);
    if let Ok(stamp) = path.metadata()?.modified() {
        let date = time::OffsetDateTime::from(stamp);
        if let Ok(dt) =
            zip::DateTime::try_from(time::PrimitiveDateTime::new(date.date(), date.time()))
        {
            opt = opt.last_modified_time(dt);
        }
    }
    Ok(opt)
}
fn method(
    f: &mut File,
    e: &Entry,
    opt: SimpleFileOptions,
    level: i64,
) -> Result<(SimpleFileOptions, bool)> {
    if level == 0 {
        return Ok((opt.compression_method(zip::CompressionMethod::Stored), true));
    }
    let mut effort = level;
    // Probe three separated regions. A poor result on every sample favors
    // STORE for the normal/fast presets. Best always attempts compression.
    if matches!(level, 1 | 6) && e.size >= 256 << 10 {
        let mut b = [0; 16384];
        let mut reducible = false;
        let mut highly = false;
        for offset in [0, e.size / 2, e.size - b.len() as u64] {
            f.seek(SeekFrom::Start(offset))?;
            f.read_exact(&mut b)?;
            let mut trial =
                flate2::write::DeflateEncoder::new(io::sink(), flate2::Compression::fast());
            trial.write_all(&b)?;
            trial.try_finish()?;
            let n = trial.total_out() as usize;
            reducible |= n < b.len();
            highly |= n < b.len() / 2;
            if highly || (reducible && (level != 6 || e.size > 4 << 20)) {
                break;
            }
        }
        f.rewind()?;
        if !reducible {
            return Ok((opt.compression_method(zip::CompressionMethod::Stored), true));
        }
        if level == 6 && highly && e.size <= 4 << 20 {
            effort = 8;
        }
    }
    Ok((
        opt.compression_method(zip::CompressionMethod::Deflated)
            .compression_level(Some(effort)),
        false,
    ))
}

pub(super) fn write(
    output: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    level: i64,
    password: &str,
    p: &Progress,
) -> Result<()> {
    let mut zip = ZipWriter::new(output);
    let width = if password.is_empty() && level != 0 {
        concurrency()
    } else {
        1
    };
    let mut at = 0;
    while at < entries.len() {
        p.check()?;
        let count = entries[at..]
            .iter()
            .take(width)
            .take_while(|e| !e.dir && (65536..=4 << 20).contains(&e.size))
            .count();
        if count > 1 {
            thread::scope(|scope| -> Result<()> {
                let mut workers = vec![];
                for i in at..at + count {
                    let e = &entries[i];
                    let path = &paths[i];
                    workers.push(scope.spawn(move || -> Result<_> {
                        let mut file = File::open(path)?;
                        let (options, store) = method(&mut file, e, options(path, e)?, level)?;
                        // The probe rewound this handle. STORE can stream straight
                        // to the final writer rather than buffering whole files.
                        if store {
                            return Ok(Pending::Store(file, options));
                        }
                        let mut builder = ZipFileBuilder::new(&e.name, options)?;
                        p.copy(&mut file, &mut builder, e.size)?;
                        Ok(Pending::Compressed(builder.finish()?))
                    }));
                }
                // Append in original order even if workers finish out of order.
                for (worker, e) in workers.into_iter().zip(&entries[at..]) {
                    match worker.join().map_err(|_| Error::Changed)?? {
                        Pending::Compressed(data) => zip.add_prepared_file(data)?,
                        Pending::Store(mut file, options) => {
                            zip.start_file(&e.name, options)?;
                            p.copy(&mut file, &mut zip, e.size)?;
                        }
                    }
                }
                Ok(())
            })?;
            at += count;
            continue;
        }
        let e = &entries[at];
        let path = &paths[at];
        at += 1;
        let mut opt = options(path, e)?;
        if e.dir {
            zip.add_directory(&e.name, opt)?;
            continue;
        }
        let mut f = File::open(path)?;
        opt = method(&mut f, e, opt, level)?.0;
        if password.is_empty() {
            zip.start_file(&e.name, opt)?;
        } else {
            zip.start_file(
                &e.name,
                opt.with_aes_encryption(zip::AesMode::Aes256, password),
            )?;
        }
        p.copy(&mut f, &mut zip, e.size)?;
    }
    zip.finish()?;
    Ok(())
}

// Clones have independent positions but refer to one open handle, including
// temporary reassembled ZIPs. Hold the lock for I/O only, never decompression.
#[derive(Clone)]
struct Reader {
    file: Arc<Mutex<File>>,
    pos: u64,
    len: u64,
}
impl Read for Reader {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let mut f = self
            .file
            .lock()
            .map_err(|_| io::Error::other("ZIP reader"))?;
        f.seek(SeekFrom::Start(self.pos))?;
        let n = f.read(b)?;
        self.pos += n as u64;
        Ok(n)
    }
}
impl Seek for Reader {
    fn seek(&mut self, start: SeekFrom) -> io::Result<u64> {
        self.pos = match start {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => self.pos.checked_add_signed(n),
            SeekFrom::End(n) => self.len.checked_add_signed(n),
        }
        .ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.pos)
    }
}
pub(super) fn extract(
    file: File,
    pending: &mut std::collections::HashMap<&str, &Entry>,
    selection: &HashSet<String>,
    root: Option<&Path>,
    p: &Progress,
) -> Result<()> {
    let reader = Reader {
        len: file.metadata()?.len(),
        file: Arc::new(Mutex::new(file)),
        pos: 0,
    };
    let zip = ZipArchive::new(reader)?;
    let mut jobs = vec![];
    for i in 0..zip.len() {
        p.check()?;
        let meta = zip.by_index_data(i)?;
        let raw = meta.name()?;
        if meta.is_symlink() {
            return Err(Error::Unsafe(raw.into_owned()));
        }
        let name = if meta.is_dir() {
            raw.trim_end_matches(['/', '\\'])
        } else {
            &raw
        };
        if meta.is_dir() && name == "." {
            continue;
        }
        let name = portable(name)?;
        if !selected(&name, selection) {
            continue;
        }
        let e = pending.remove(name.as_str()).ok_or(Error::Changed)?;
        if meta.is_dir() != e.dir || meta.size() != e.size || meta.encrypted() {
            return Err(Error::Changed);
        }
        if let Some(root) = root {
            let dest = root.join(&e.name);
            extraction::directory(if e.dir {
                &dest
            } else {
                dest.parent().ok_or(Error::Changed)?
            })?;
        }
        if !e.dir {
            jobs.push((i, e));
        }
    }
    let count = concurrency().min(jobs.len());
    thread::scope(|s| -> Result<()> {
        let mut workers = vec![];
        for k in 0..count {
            let mut input = zip.clone();
            let jobs = &jobs;
            workers.push(s.spawn(move || -> Result<()> {
                for &(i, e) in jobs.iter().skip(k).step_by(count) {
                    p.check()?;
                    let mut data = input.by_index(i)?;
                    if let Some(root) = root {
                        extraction::file(p, &mut data, &root.join(&e.name), e.size)?;
                    } else {
                        p.copy(&mut data, &mut io::sink(), e.size)?;
                    }
                }
                Ok(())
            }));
        }
        for worker in workers {
            worker.join().map_err(|_| Error::Changed)??;
        }
        Ok(())
    })
}
