//! Classic multi-disk ZIP. Unlike .zip.001, disk numbers and relative
//! offsets must be translated in both directions (APPNOTE 4.3, 8.5).
use super::*;
use std::io::{Seek, SeekFrom};

const EOCD: usize = 22;
fn word(b: &[u8], i: usize) -> usize {
    u16::from_le_bytes(b[i..i + 2].try_into().unwrap()) as usize
}
fn long(b: &[u8], i: usize) -> u64 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as u64
}
fn read<const N: usize>(f: &mut File, at: u64) -> Result<[u8; N]> {
    f.seek(SeekFrom::Start(at))?;
    let mut b = [0; N];
    f.read_exact(&mut b)?;
    Ok(b)
}
fn patch(f: &mut File, at: u64, b: &[u8]) -> Result<()> {
    f.seek(SeekFrom::Start(at))?;
    f.write_all(b)?;
    Ok(())
}
fn end(f: &mut File) -> Result<(u64, [u8; EOCD])> {
    let size = f.metadata()?.len();
    let mut tail = vec![0; size.min((EOCD + 65535) as u64) as usize];
    let start = size - tail.len() as u64;
    f.seek(SeekFrom::Start(start))?;
    f.read_exact(&mut tail)?;
    let (i, b) = tail
        .windows(EOCD)
        .enumerate()
        .rev()
        .find(|(i, b)| b.starts_with(b"PK\x05\x06") && i + EOCD + word(b, 20) == tail.len())
        .ok_or(Error::Changed)?;
    if word(b, 10) == 65535 || long(b, 16) == u32::MAX as u64 {
        return Err(Error::Unsupported);
    }
    Ok((start + i as u64, b.try_into().unwrap()))
}

fn central(f: &mut File, at: u64) -> Result<([u8; 46], u64)> {
    let b = read::<46>(f, at)?;
    if !b.starts_with(b"PK\x01\x02") {
        return Err(Error::Changed);
    }
    let next = at + (46 + word(&b, 28) + word(&b, 30) + word(&b, 32)) as u64;
    Ok((b, next))
}

pub(super) fn base(path: &Path) -> Option<PathBuf> {
    let s = path.extension()?.to_str()?;
    if s.eq_ignore_ascii_case("zip") {
        return (path.with_extension("z01").exists() || path.with_extension("Z01").exists())
            .then(|| path.to_owned());
    }
    let n = s.strip_prefix(['z', 'Z'])?;
    if !(2..=5).contains(&n.len())
        || !n.bytes().all(|b| b.is_ascii_digit())
        || n.parse::<usize>().ok()? == 0
    {
        return None;
    }
    let zip = path.with_extension("zip");
    Some(if zip.exists() {
        zip
    } else {
        path.with_extension("ZIP")
    })
}
fn part(path: &Path, n: usize) -> PathBuf {
    let file = path.with_extension(format!("z{n:02}"));
    if file.exists() {
        file
    } else {
        path.with_extension(format!("Z{n:02}"))
    }
}
pub(super) fn join(path: &Path, zip: PathBuf, p: &Progress) -> Result<(File, PathBuf, usize)> {
    let mut last = volumes::regular(&zip, 0)?;
    let (tail, mut eof) = end(&mut last)?;
    let count = word(&eof, 4);
    if count == 0 {
        if path != zip {
            return Err(Error::Volume(1));
        }
        last.rewind()?;
        return Ok((last, zip, 1));
    }
    if count >= volumes::MAX_PARTS {
        return Err(Error::Limit);
    }
    let mut temp = tempfile::tempfile()?;
    let mut starts = vec![];
    for n in 1..=count + 1 {
        p.check()?;
        starts.push(temp.stream_position()?);
        let segment = if n <= count {
            part(&zip, n)
        } else {
            zip.clone()
        };
        let mut file = volumes::regular(&segment, n)?;
        let size = file.metadata()?.len();
        if size == 0 || starts[n - 1] + size >= u32::MAX as u64 {
            return Err(Error::Limit);
        }
        volumes::transfer(&mut file, &mut temp, p)?;
    }
    let end_at = starts[count] + tail;
    let directory = starts.get(word(&eof, 6)).ok_or(Error::Changed)? + long(&eof, 16);
    let mut at = directory;
    let entries = word(&eof, 10);
    for _ in 0..entries {
        p.check()?;
        let (mut rec, next) = central(&mut temp, at)?;
        let disk = word(&rec, 34);
        let local = starts.get(disk).ok_or(Error::Changed)? + long(&rec, 42);
        if local >= directory || next > end_at || read::<4>(&mut temp, local)? != *b"PK\x03\x04" {
            return Err(Error::Changed);
        }
        rec[34..36].fill(0);
        rec[42..46].copy_from_slice(&(local as u32).to_le_bytes());
        patch(&mut temp, at, &rec)?;
        at = next;
    }
    if at != end_at || at - directory != long(&eof, 12) {
        return Err(Error::Changed);
    }
    eof[4..8].fill(0);
    eof[8..10].copy_from_slice(&(entries as u16).to_le_bytes());
    eof[16..20].copy_from_slice(&(directory as u32).to_le_bytes());
    patch(&mut temp, end_at, &eof)?;
    temp.rewind()?;
    Ok((temp, zip, count + 1))
}

pub(super) fn split(
    tmp: tempfile::NamedTempFile,
    path: &Path,
    limit: u64,
    p: &Progress,
) -> Result<Vec<PathBuf>> {
    let mut tmp = tmp;
    let f = tmp.as_file_mut();
    let size = f.metadata()?.len();
    if part(path, 1).exists() {
        return Err(Error::Exists);
    }
    if size <= limit {
        tmp.persist_noclobber(path).map_err(|e| e.error)?;
        return Ok(vec![path.to_owned()]);
    }
    if size + 4 >= u32::MAX as u64 {
        return Err(Error::Unsupported);
    }
    let (tail, mut eof) = end(f)?;
    let directory = long(&eof, 16);
    let mut at = directory;
    let mut headers = vec![];
    let mut records = vec![];
    for _ in 0..word(&eof, 10) {
        p.check()?;
        let (rec, next) = central(f, at)?;
        let local = long(&rec, 42);
        let h = read::<30>(f, local)?;
        if !h.starts_with(b"PK\x03\x04") || word(&rec, 34) != 0 {
            return Err(Error::Unsupported);
        }
        headers.push((
            local + 4,
            local + 4 + (30 + word(&h, 26) + word(&h, 28)) as u64,
        ));
        headers.push((at + 4, next + 4));
        records.push((at, rec, local + 4));
        at = next;
    }
    if at != tail {
        return Err(Error::Unsupported);
    }
    headers.push((tail + 4, size + 4));
    headers.sort_unstable();
    let mut starts = vec![0];
    let mut first = 0;
    // Keep each local header, central record and end record on a single disk.
    for (lo, hi) in headers {
        if hi - lo > limit {
            return Err(Error::Limit);
        }
        while hi > first + limit {
            first = (first + limit).min(lo);
            starts.push(first);
            if starts.len() > volumes::MAX_PARTS {
                return Err(Error::Limit);
            }
        }
    }
    let disk = |offset: u64| starts.partition_point(|s| *s <= offset) - 1;
    let last = starts.len() - 1;
    let mut here = 0u16;
    for (at, mut rec, local) in records {
        let n = disk(local);
        rec[34..36].copy_from_slice(&(n as u16).to_le_bytes());
        rec[42..46].copy_from_slice(&((local - starts[n]) as u32).to_le_bytes());
        patch(f, at, &rec)?;
        if disk(at + 4) == last {
            here += 1;
        }
    }
    let n = disk(directory + 4);
    eof[4..6].copy_from_slice(&(last as u16).to_le_bytes());
    eof[6..8].copy_from_slice(&(n as u16).to_le_bytes());
    eof[8..10].copy_from_slice(&here.to_le_bytes());
    eof[16..20].copy_from_slice(&((directory + 4 - starts[n]) as u32).to_le_bytes());
    patch(f, tail, &eof)?;
    f.rewind()?;
    let mut pending = vec![];
    starts.push(size + 4);
    for (i, w) in starts.windows(2).enumerate() {
        let name = if i == last {
            path.to_owned()
        } else {
            path.with_extension(format!("z{:02}", i + 1))
        };
        let mut part = tempfile::NamedTempFile::new_in(volumes::parent(path))?;
        if i == 0 {
            part.write_all(b"PK\x07\x08")?;
        }
        let len = w[1] - w[0] - if i == 0 { 4 } else { 0 };
        volumes::transfer(&mut f.take(len), part.as_file_mut(), p)?;
        part.as_file().sync_all()?;
        pending.push((part.into_temp_path(), name));
    }
    // Publish the .zip file (the normal entry point) last.
    pending.reverse();
    volumes::publish(pending, p)
}
