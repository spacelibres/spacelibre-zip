//! Native PNA volumes. AHED numbers start at zero, file names at one.
//! ANXT precedes AEND on every non-final part. Only data chunks may be split.
use super::*;
use volumes::{MAX_PARTS, parent};

pub(in crate::archive) fn base(path: &Path) -> Option<(PathBuf, usize)> {
    let ext = path.extension()?.to_str()?;
    if !ext.eq_ignore_ascii_case("pna") {
        return None;
    }
    let (stem, num) = path.file_stem()?.to_str()?.rsplit_once(".part")?;
    if stem.is_empty() || num.starts_with('0') || !num.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((
        path.with_file_name(format!("{stem}.{ext}")),
        num.parse().ok()?,
    ))
}
fn part(path: &Path, n: usize) -> Result<PathBuf> {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or(Error::Unsupported)?;
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .ok_or(Error::Unsupported)?;
    Ok(path.with_file_name(format!("{stem}.part{n}.{ext}")))
}
fn header(w: &mut dyn Write, i: usize) -> Result<()> {
    w.write_all(SIGNATURE)?;
    chunk(w, b"AHED", &(i as u64).to_be_bytes())?;
    Ok(())
}
fn expect_header(src: &mut BufReader<File>, i: usize, p: &Progress) -> Result<()> {
    let mut sig = [0; 8];
    src.read_exact(&mut sig)?;
    let c = next(src, p)?;
    if &sig != SIGNATURE || &c.tag != b"AHED" || c.meta != (i as u64).to_be_bytes() {
        return Err(Error::Volume(i + 1));
    }
    Ok(())
}

// Joining is a validated linear scan. Keep only chunk offsets and spool the
// inner records to disk for the normal and solid readers.
pub(in crate::archive) fn join(
    path: PathBuf,
    requested: usize,
    p: &Progress,
) -> Result<(File, PathBuf, usize)> {
    let mut out = tempfile::tempfile()?;
    header(&mut out, 0)?;
    let mut remaining = MAX_BYTES + (512 << 20);
    for n in 1..=MAX_PARTS {
        p.check()?;
        let file = volumes::regular(&part(&path, n)?, n)?;
        remaining = remaining
            .checked_sub(file.metadata()?.len())
            .ok_or(Error::Limit)?;
        let mut src = BufReader::new(file);
        expect_header(&mut src, n - 1, p)?;
        let first = src.stream_position()?;
        let mut more = false;
        let end = loop {
            let pos = src.stream_position()?;
            let c = next(&mut src, p)?;
            match &c.tag {
                b"ANXT" if c.len == 0 => {
                    let terminator = next(&mut src, p)?;
                    if &terminator.tag != b"AEND" || terminator.len != 0 {
                        return Err(Error::Volume(n));
                    }
                    more = true;
                    break pos;
                }
                b"AEND" if c.len == 0 => break pos,
                b"AHED" | b"ANXT" | b"AEND" => return Err(Error::Volume(n)),
                _ => {}
            }
        };
        if !src.fill_buf()?.is_empty() || first == end {
            return Err(Error::Volume(n));
        }
        src.seek(SeekFrom::Start(first))?;
        let mut left = end - first;
        while left > 0 {
            p.check()?;
            let data = src.fill_buf()?;
            let len = left.min(data.len() as u64) as usize;
            if len == 0 {
                return Err(Error::Changed);
            }
            out.write_all(&data[..len])?;
            src.consume(len);
            left -= len as u64;
        }
        if !more {
            if requested > n || part(&path, n + 1)?.try_exists()? {
                return Err(Error::Volume(n + 1));
            }
            chunk(&mut out, b"AEND", &[])?;
            out.rewind()?;
            return Ok((out, path, n));
        }
    }
    Err(Error::Limit)
}

pub(in crate::archive) fn split(
    src: &mut File,
    path: &Path,
    limit: u64,
    p: &Progress,
) -> Result<Vec<PathBuf>> {
    // A native set must not shadow leftovers from an older, longer set.
    for item in fs::read_dir(parent(path))? {
        p.check()?;
        if base(&item?.path()).is_some_and(|(b, _)| b.file_name() == path.file_name()) {
            return Err(Error::Exists);
        }
    }
    src.rewind()?;
    let mut input = BufReader::new(src.try_clone()?);
    expect_header(&mut input, 0, p)?;
    let mut pending = vec![];
    let make = |n: usize| -> Result<_> {
        if n >= MAX_PARTS {
            return Err(Error::Limit);
        }
        let mut tmp = tempfile::NamedTempFile::new_in(parent(path))?;
        header(&mut tmp, n)?;
        Ok(tmp)
    };
    let mut tmp = make(0)?;
    // Reserve signature + AHED (28) and ANXT + AEND (24).
    let capacity = limit - 52;
    let mut free = capacity;
    loop {
        let c = next(&mut input, p)?;
        if &c.tag == b"AEND" {
            break;
        }
        let data = matches!(&c.tag, b"FDAT" | b"SDAT");
        if c.len > NAME_LIMIT as u64 + 6 || (!data && c.len + 12 > capacity) {
            return Err(Error::Limit);
        }
        let mut buf = vec![0; c.len as usize];
        input.seek(SeekFrom::Start(c.offset))?;
        input.read_exact(&mut buf)?;
        input.seek_relative(4)?;
        let mut rest = buf.as_slice();
        loop {
            p.check()?;
            if free < 12 + if data { 1 } else { rest.len() as u64 } {
                chunk(&mut tmp, b"ANXT", &[])?;
                chunk(&mut tmp, b"AEND", &[])?;
                pending.push((tmp.into_temp_path(), part(path, pending.len() + 1)?));
                tmp = make(pending.len())?;
                free = capacity;
            }
            let n = (free - 12).min(rest.len() as u64) as usize;
            chunk(&mut tmp, &c.tag, &rest[..n])?;
            free -= 12 + n as u64;
            rest = &rest[n..];
            if rest.is_empty() {
                break;
            }
        }
    }
    chunk(&mut tmp, b"AEND", &[])?;
    pending.push((tmp.into_temp_path(), part(path, pending.len() + 1)?));
    volumes::publish(pending, p)
}
