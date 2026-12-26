//! Numbered byte volumes (.001, .002, …) and native RAR sets.
//! Numbered streams remain byte-for-byte concatenable by other archivers.
use super::{extended::Mode, *};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{BufWriter, Seek},
};

pub(super) const MAX_PARTS: usize = 10_000;

fn suffix(base: &Path, tail: &str) -> PathBuf {
    let mut name = base.as_os_str().to_owned();
    name.push(tail);
    name.into()
}
pub(super) fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|s| !s.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}
fn number(s: &str) -> Option<usize> {
    (s.len() >= 3 && s.len() <= 5 && s.bytes().all(|c| c.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}
pub(super) fn numeric(path: &Path) -> Option<PathBuf> {
    let n = number(path.extension()?.to_str()?)?;
    let base = path.with_extension("");
    (n != 0 && format(&base).is_some()).then_some(base)
}
pub(super) fn rar_path(path: &Path) -> bool {
    rars::volume_name::parse(path).is_some_and(|n| {
        !n.self_extracting
            && (n.width > 0
                || n.index.is_some_and(|i| i > 0 && i <= 100)
                || (n.index == Some(0)
                    && (path.with_extension("r00").exists()
                        || path.with_extension("R00").exists())))
    })
}
pub(super) fn logical_name(path: &Path) -> Option<PathBuf> {
    if let Some((base, _)) = pna::parts::base(path) {
        return Some(base);
    }
    if format(path).is_some_and(|f| f.kind == Kind::Swm) {
        return wim::first(path).ok();
    }
    if let Some(base) = numeric(path).or_else(|| volumes_zip::base(path)) {
        return Some(base);
    }
    if rar_path(path) {
        let stem = path.file_stem()?.to_str()?;
        let base = if rars::volume_name::part_width(path).is_some() {
            stem.rsplit_once('.')?.0
        } else {
            stem
        };
        return Some(path.with_file_name(format!("{base}.rar")));
    }
    None
}
pub fn same_set(paths: &[PathBuf]) -> bool {
    let Some(first) = paths.first().and_then(|p| logical_name(p)) else {
        return false;
    };
    paths.iter().all(|p| {
        logical_name(p).as_ref() == Some(&first)
            || p == &first
            || p == &suffix(&first, ".parts.json")
    })
}
fn parts(base: &Path) -> Result<BTreeMap<usize, PathBuf>> {
    let mut found = BTreeMap::new();
    let stem = base.file_name().ok_or(Error::Unsupported)?;
    for item in fs::read_dir(parent(base))? {
        let file = item?.path();
        if file.file_stem() != Some(stem) {
            continue;
        }
        let Some(n) = file.extension().and_then(|s| s.to_str()).and_then(number) else {
            continue;
        };
        if n == 0 || n > MAX_PARTS || found.insert(n, file).is_some() {
            return Err(Error::Volume(n));
        }
    }
    Ok(found)
}
pub(super) fn regular(path: &Path, n: usize) -> Result<File> {
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) {
        return Err(Error::Volume(n));
    }
    Ok(File::open(path)?)
}
pub(super) fn transfer(
    reader: &mut dyn Read,
    writer: &mut dyn Write,
    p: &Progress,
) -> Result<[u8; 32]> {
    let mut digest = Sha256::new();
    let mut buf = [0; 65536];
    loop {
        p.check()?;
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        digest.update(&buf[..n]);
        writer.write_all(&buf[..n])?;
    }
    Ok(digest.finalize().into())
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Manifest {
    part_bytes: u64,
    size: u64,
    sha256: Vec<[u8; 32]>,
}

pub(super) fn split(src: &mut File, dest: &Path, limit: u64, p: &Progress) -> Result<Vec<PathBuf>> {
    let size = src.metadata()?.len();
    let count = size.div_ceil(limit).max(1) as usize;
    if count > MAX_PARTS {
        return Err(Error::Limit);
    }
    let dir = parent(dest);
    let manifest = suffix(dest, ".parts.json");
    if manifest.try_exists()? || !parts(dest)?.is_empty() {
        return Err(Error::Exists);
    }
    let mut info = Manifest {
        part_bytes: limit,
        size,
        sha256: Vec::with_capacity(count),
    };
    let mut pending = Vec::new();
    src.rewind()?;
    for n in 1..=count {
        let path = suffix(dest, &format!(".{n:03}"));
        let mut f = tempfile::NamedTempFile::new_in(dir)?;
        let hash = transfer(&mut src.take(limit), f.as_file_mut(), p)?;
        f.as_file().sync_all()?;
        info.sha256.push(hash);
        pending.push((f.into_temp_path(), path));
    }
    let mut index = tempfile::NamedTempFile::new_in(dir)?;
    let mut writer = BufWriter::new(index.as_file_mut());
    serde_json::to_writer(&mut writer, &info).map_err(extended::other)?;
    writer.flush()?;
    drop(writer);
    index.as_file().sync_all()?;
    pending.push((index.into_temp_path(), manifest));
    let mut list = publish(pending, p)?;
    list.pop();
    Ok(list)
}
pub(super) fn publish(
    pending: Vec<(tempfile::TempPath, PathBuf)>,
    p: &Progress,
) -> Result<Vec<PathBuf>> {
    // Publish the first part last. A failed publish only rolls back paths
    // created by this operation. Existing files are never replaced.
    let mut completed = Vec::new();
    for (temp, path) in pending.into_iter().rev() {
        let result = p.check().and_then(|_| {
            temp.persist_noclobber(&path)
                .map_err(|e| Error::from(e.error))
        });
        if let Err(err) = result {
            for file in completed {
                let _ = fs::remove_file(file);
            }
            return Err(err);
        }
        completed.push(path);
    }
    completed.reverse();

    Ok(completed)
}

pub(super) fn open(path: &Path, p: &Progress) -> Result<(File, PathBuf, usize)> {
    if let Some((base, n)) = pna::parts::base(path) {
        return pna::parts::join(base, n, p);
    }
    if format(path).is_some_and(|f| f.kind == Kind::Swm) {
        return wim::join(path, p);
    }
    if let Some(zip) = volumes_zip::base(path) {
        return volumes_zip::join(path, zip, p);
    }
    let Some(base) = numeric(path) else {
        return Ok((File::open(path)?, path.to_owned(), 1));
    };
    let parts = parts(&base)?;
    let index = suffix(&base, ".parts.json");
    let meta = if index.try_exists()? {
        let f = regular(&index, 1)?;
        if f.metadata()?.len() > 2 << 20 {
            return Err(Error::Limit);
        }
        let m: Manifest =
            serde_json::from_reader(BufReader::new(f)).map_err(|_| Error::Volume(1))?;
        if m.part_bytes == 0
            || m.sha256.is_empty()
            || m.sha256.len() > MAX_PARTS
            || m.size.div_ceil(m.part_bytes).max(1) != m.sha256.len() as u64
        {
            return Err(Error::Volume(1));
        }
        Some(m)
    } else {
        None
    };
    let last = parts.last_key_value().map_or(0, |(n, _)| *n);
    let count = meta.as_ref().map_or(last, |m| m.sha256.len());
    if count == 0 || last > count {
        return Err(Error::Volume(count + 1));
    }
    let mut tmp = tempfile::tempfile()?;
    let mut total = 0u64;
    for n in 1..=count {
        let f = regular(parts.get(&n).ok_or(Error::Volume(n))?, n)?;
        let size = f.metadata()?.len();
        total = total.checked_add(size).ok_or(Error::Limit)?;
        if total > MAX_BYTES * 2 {
            return Err(Error::Limit);
        }
        let hash = transfer(&mut f.take(size), &mut tmp, p)?;
        if let Some(m) = &meta
            && (hash != m.sha256[n - 1]
                || (n < count && size != m.part_bytes)
                || (n == count && total != m.size))
        {
            return Err(Error::Volume(n));
        }
    }
    tmp.rewind()?;
    Ok((tmp, base, count))
}

pub(super) fn rar(
    path: &Path,
    password: &str,
    p: &Progress,
    mode: &mut Mode<'_>,
) -> Result<(usize, u64)> {
    use rars::{ArchiveReader, volume_name};

    let files = volume_name::find_set(path);
    if files.is_empty() || files.len() > MAX_PARTS {
        return Err(Error::Limit);
    }
    let mut archives = vec![];
    let mut bytes = 0u64;
    for (i, part) in files.iter().enumerate() {
        p.check()?;
        if volume_name::parse(part).and_then(|v| v.index) != Some(i) {
            return Err(Error::Volume(i + 1));
        }
        let f = regular(part, i + 1)?;
        bytes = bytes.checked_add(f.metadata()?.len()).ok_or(Error::Limit)?;
        if bytes > MAX_BYTES * 2 {
            return Err(Error::Limit);
        }
        let ar = ArchiveReader::read_reader_with_options(f, rar_options(password))?;
        if !ar.is_volume() || ar.volume_index().is_some_and(|index| index != i as u64) {
            return Err(Error::Volume(i + 1));
        }
        if ar.has_next_volume() == Some(true) && i + 1 == files.len() {
            return Err(Error::Volume(i + 2));
        }
        if ar.has_next_volume() == Some(false) && i + 1 < files.len() {
            return Err(Error::Volume(i + 2));
        }
        archives.push(ar);
    }

    let encoding = rars::detect_volume_legacy_name_encoding(&archives);
    let mut members = vec![];
    let mut wanted = std::collections::HashMap::new();
    for m in rars::volume_members(&archives)? {
        p.check()?;
        let name = std::str::from_utf8(&m.decoded_name(encoding)?)
            .map_err(|_| Error::Unsafe(m.meta.name_lossy()))?
            .to_owned();
        let meta = m.meta;
        if meta.is_redirection || meta.file_attr & 0xf000 == 0xa000 {
            return Err(Error::Unsafe(name));
        }
        let e = Entry {
            name,
            dir: meta.is_directory,
            size: meta.unpacked_size,
            packed: Some(meta.packed_size),
            encrypted: meta.is_encrypted,
        };
        if !e.dir && mode.wants(&e.name)? {
            wanted.insert(meta.name, members.len());
        }
        members.push(e);
        if members.len() > MAX_FILES {
            return Err(Error::Limit);
        }
    }
    if matches!(mode, Mode::List(_)) {
        for e in members {
            mode.entry(e, &mut io::empty())?;
        }
        return Ok((files.len(), bytes));
    }
    let temp = tempfile::tempdir()?;
    if !wanted.is_empty() {
        let result = rars::extract_volumes_to_with_options(&archives, rar_options(password), |m| {
            if p.cancel.load(Relaxed) {
                return Err(rars::Error::WriterFailure("cancelled"));
            }
            if !m.is_directory
                && let Some(i) = wanted.get(m.name_bytes())
            {
                return Ok(Box::new(File::create_new(temp.path().join(i.to_string()))?));
            }
            Ok(Box::new(io::sink()))
        });
        p.check()?;
        result?;
    }
    for (i, e) in members.into_iter().enumerate() {
        if !e.dir && mode.wants(&e.name)? && e.size > 0 {
            mode.entry(e, &mut File::open(temp.path().join(i.to_string()))?)?;
        } else {
            mode.entry(e, &mut io::empty())?;
        }
    }
    Ok((files.len(), bytes))
}
