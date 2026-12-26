//! PKZIP and ZIP64 volumes. Unlike .zip.001, disk numbers and relative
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
    Ok((start + i as u64, b.try_into().unwrap()))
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
const SENTINEL: u64 = u32::MAX as u64;
fn wide(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}
fn put16(b: &mut [u8], i: usize, n: usize) {
    b[i..i + 2].copy_from_slice(&(n.min(65535) as u16).to_le_bytes());
}
fn put32(b: &mut [u8], i: usize, n: u64) {
    b[i..i + 4].copy_from_slice(&(n.min(SENTINEL) as u32).to_le_bytes());
}
fn absolute(starts: &[u64], disk: usize, offset: u64) -> Result<u64> {
    let base = starts.get(disk).ok_or(Error::Changed)?;
    let pos = base.checked_add(offset).ok_or(Error::Changed)?;
    if pos > 2 * MAX_BYTES || starts.get(disk + 1).is_some_and(|&next| pos >= next) {
        return Err(Error::Changed);
    }
    Ok(pos)
}
fn locator(f: &mut File, tail: u64) -> Result<Option<[u8; 20]>> {
    if tail < 20 {
        return Ok(None);
    }
    let loc = read::<20>(f, tail - 20)?;
    Ok(loc.starts_with(b"PK\x06\x07").then_some(loc))
}
struct Directory {
    start: u64,
    end: u64,
    count: usize,
    zip64: bool,
}
impl Directory {
    fn parse(f: &mut File, tail: u64, e: &[u8], starts: &[u64]) -> Result<Self> {
        let loc = locator(f, tail)?;
        let (end, disk, offset, len, count) = if let Some(l) = loc {
            let index = long(&l, 4) as usize;
            let at = absolute(starts, index, wide(&l, 8))?;
            let b = read::<56>(f, at)?;
            if !b.starts_with(b"PK\x06\x06")
                || wide(&b, 4) != 44
                || at + 56 != tail - 20
                || long(&l, 16) != starts.len() as u64
                || long(&b, 16) != index as u64
            {
                return Err(Error::Changed);
            }
            (
                at,
                long(&b, 20) as usize,
                wide(&b, 48),
                wide(&b, 40),
                wide(&b, 32),
            )
        } else {
            (
                tail,
                word(e, 6),
                long(e, 16),
                long(e, 12),
                word(e, 10) as u64,
            )
        };
        let start = absolute(starts, disk, offset)?;
        if start.checked_add(len) != Some(end) {
            return Err(Error::Changed);
        }
        if count > MAX_FILES as u64 || len > 256 << 20 {
            return Err(Error::Limit);
        }
        Ok(Self {
            start,
            end,
            count: count as usize,
            zip64: loc.is_some(),
        })
    }
    fn footer(&self, starts: &[u64], here: usize) -> Vec<u8> {
        let last = starts.len() - 1;
        let disk = starts.partition_point(|&s| s <= self.start) - 1;
        let rel = self.start - starts[disk];
        let bytes = self.end - self.start;
        let mut out = vec![];
        if self.zip64 || self.count >= 65535 || rel >= SENTINEL || bytes >= SENTINEL {
            out.extend_from_slice(b"PK\x06\x06");
            out.extend(44u64.to_le_bytes());
            out.extend(45u16.to_le_bytes());
            out.extend(45u16.to_le_bytes());
            out.extend((last as u32).to_le_bytes());
            out.extend((disk as u32).to_le_bytes());
            for v in [here as u64, self.count as u64, bytes, rel] {
                out.extend(v.to_le_bytes());
            }
            out.extend_from_slice(b"PK\x06\x07");
            out.extend((last as u32).to_le_bytes());
            out.extend((self.end - starts[last]).to_le_bytes());
            out.extend((starts.len() as u32).to_le_bytes());
        }
        let mut end = [0; 22];
        end[..4].copy_from_slice(b"PK\x05\x06");
        for (i, n) in [last, disk, here, self.count].into_iter().enumerate() {
            put16(&mut end, 4 + i * 2, n);
        }
        put32(&mut end, 12, bytes);
        put32(&mut end, 16, rel);
        out.extend(end);
        out
    }
}

// ZIP64 extra values only occur for saturated fields, in spec order.
// Rewrite just the address and disk fields. Sizes, AES and names are kept.
struct Record {
    bytes: Vec<u8>,
    local: u64,
    size_fields: usize,
    extra: std::ops::Range<usize>,
}
impl Record {
    fn read(f: &mut File, at: &mut u64, dir: &Directory, starts: &[u64]) -> Result<Self> {
        let b = read::<46>(f, *at)?;
        let first = 46 + word(&b, 28);
        let stop = first + word(&b, 30);
        let size = stop + word(&b, 32);
        *at += size as u64;
        if !b.starts_with(b"PK\x01\x02") || *at > dir.end {
            return Err(Error::Changed);
        }
        let mut bytes = vec![0; size];
        bytes[..46].copy_from_slice(&b);
        f.read_exact(&mut bytes[46..])?;
        let mut extra = stop..stop;
        let mut i = first;
        while i + 4 <= stop {
            let next = i + 4 + word(&bytes, i + 2);
            if next > stop {
                return Err(Error::Changed);
            }
            if word(&bytes, i) == 1 {
                extra = i..next;
                break;
            }
            i = next;
        }
        let size_fields = [20, 24]
            .into_iter()
            .filter(|&pos| long(&b, pos) == SENTINEL)
            .count()
            * 8;
        let mut offset = long(&b, 42);
        let mut disk = word(&b, 34);
        let mut k = extra.start + 4 + size_fields;
        if offset == SENTINEL {
            if k + 8 > extra.end {
                return Err(Error::Changed);
            }
            offset = wide(&bytes, k);
            k += 8;
        }
        if disk == 65535 {
            if k + 4 > extra.end {
                return Err(Error::Changed);
            }
            disk = long(&bytes, k) as usize;
        }
        if size_fields > 0 && extra.start + 4 + size_fields > extra.end {
            return Err(Error::Changed);
        }
        let local = absolute(starts, disk, offset)?;
        if local >= dir.start || read::<4>(f, local)? != *b"PK\x03\x04" {
            return Err(Error::Changed);
        }
        Ok(Self {
            bytes,
            local,
            size_fields,
            extra,
        })
    }
    fn relocate(mut self, disk: usize, addr: u64) -> Result<Vec<u8>> {
        let b = &mut self.bytes;
        put16(b, 34, disk);
        put32(b, 42, addr);
        let mut fields = Vec::new();
        if self.size_fields > 0 || addr >= SENTINEL {
            fields.extend(1u16.to_le_bytes());
            fields.extend(
                ((self.size_fields + if addr >= SENTINEL { 8 } else { 0 }) as u16).to_le_bytes(),
            );
            if self.size_fields > 0 {
                let pos = self.extra.start + 4;
                fields.extend_from_slice(&b[pos..pos + self.size_fields]);
            }
            if addr >= SENTINEL {
                fields.extend(addr.to_le_bytes());
            }
            let version = word(b, 6).max(45);
            put16(b, 6, version);
        }
        let n = word(b, 30) - self.extra.len() + fields.len();
        if n > 65535 {
            return Err(Error::Limit);
        }
        put16(b, 30, n);
        b.splice(self.extra, fields);
        Ok(self.bytes)
    }
}

pub(super) fn join(path: &Path, zip: PathBuf, p: &Progress) -> Result<(File, PathBuf, usize)> {
    let mut last = volumes::regular(&zip, 0)?;
    let (tail, eof) = end(&mut last)?;
    let count = if let Some(l) = locator(&mut last, tail)? {
        (long(&l, 16) as usize)
            .checked_sub(1)
            .ok_or(Error::Changed)?
    } else {
        word(&eof, 4)
    };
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
        let start = temp.stream_position()?;
        starts.push(start);
        let segment = if n <= count {
            part(&zip, n)
        } else {
            zip.clone()
        };
        let mut file = volumes::regular(&segment, n)?;
        let size = file.metadata()?.len();
        if size == 0 || size > MAX_BYTES * 2 - start {
            return Err(Error::Limit);
        }
        copy_bytes(&mut file, &mut temp, size, p)?;
    }
    let mut dir = Directory::parse(&mut temp, starts[count] + tail, &eof, &starts)?;
    let mut output = vec![];
    let mut pos = dir.start;
    for _ in 0..dir.count {
        p.check()?;
        let rec = Record::read(&mut temp, &mut pos, &dir, &starts)?;
        let local = rec.local;
        output.extend(rec.relocate(0, local)?);
    }
    if pos != dir.end {
        return Err(Error::Changed);
    }
    dir.end = dir.start + output.len() as u64;
    temp.seek(SeekFrom::Start(dir.start))?;
    temp.write_all(&output)?;
    temp.write_all(&dir.footer(&[0], dir.count))?;
    let size = temp.stream_position()?;
    temp.set_len(size)?;
    temp.rewind()?;
    Ok((temp, zip, count + 1))
}
fn copy_bytes(r: &mut dyn Read, w: &mut File, mut n: u64, p: &Progress) -> Result<()> {
    let mut b = vec![0; 262144];
    while n > 0 {
        p.check()?;
        let len = n.min(b.len() as u64) as usize;
        r.read_exact(&mut b[..len])?;
        w.write_all(&b[..len])?;
        n -= len as u64;
    }
    Ok(())
}
fn place(starts: &mut Vec<u64>, limit: u64, start: u64, len: u64) -> Result<()> {
    if len > limit {
        return Err(Error::Limit);
    }
    while start + len > starts[starts.len() - 1] + limit {
        let next = (starts[starts.len() - 1] + limit).min(start);
        if starts.len() >= volumes::MAX_PARTS {
            return Err(Error::Limit);
        }
        starts.push(next);
    }
    Ok(())
}
pub(super) fn split(
    mut tmp: tempfile::NamedTempFile,
    path: &Path,
    limit: u64,
    p: &Progress,
    force64: bool,
) -> Result<Vec<PathBuf>> {
    let f = tmp.as_file_mut();
    let size = f.metadata()?.len();
    if part(path, 1).exists() {
        return Err(Error::Exists);
    }
    if size <= limit && !force64 {
        tmp.persist_noclobber(path).map_err(|e| e.error)?;
        return Ok(vec![path.to_owned()]);
    }
    let (tail, eof) = end(f)?;
    let source = Directory::parse(f, tail, &eof, &[0])?;
    let prefix = if size <= limit && size + 76 <= limit {
        0
    } else {
        4
    };
    let mut starts = vec![0];
    let mut pos = source.start;
    let mut output = vec![];
    let mut ranges = vec![];
    let mut previous = 0;
    for _ in 0..source.count {
        p.check()?;
        let rec = Record::read(f, &mut pos, &source, &[0])?;
        let local = rec.local + prefix;
        if local < previous {
            return Err(Error::Changed);
        }
        let h = read::<30>(f, rec.local)?;
        let len = (30 + word(&h, 26) + word(&h, 28)) as u64;
        place(&mut starts, limit, local, len)?;
        previous = local + len;
        let disk = starts.len() - 1;
        let bytes = rec.relocate(disk, local - starts[disk])?;
        ranges.push((
            source.start + prefix + output.len() as u64,
            bytes.len() as u64,
        ));
        output.extend(bytes);
    }
    if pos != source.end {
        return Err(Error::Changed);
    }
    let mut here = 0;
    for &(at, len) in &ranges {
        let parts = starts.len();
        place(&mut starts, limit, at, len)?;
        if parts != starts.len() {
            here = 0;
        }
        here += 1;
    }
    let dir = Directory {
        start: source.start + prefix,
        end: source.start + prefix + output.len() as u64,
        count: source.count,
        zip64: force64 || source.zip64 || size >= SENTINEL || source.count >= 65535,
    };
    let parts = starts.len();
    place(&mut starts, limit, dir.end, if dir.zip64 { 98 } else { 22 })?;
    if parts != starts.len() {
        here = 0;
    }
    output.extend(dir.footer(&starts, here));
    let last = starts.len() - 1;
    starts.push(dir.start + output.len() as u64);
    f.rewind()?;
    let mut bytes = f.take(source.start).chain(io::Cursor::new(output));
    let mut pending = vec![];
    for (i, w) in starts.windows(2).enumerate() {
        let name = if i == last {
            path.to_owned()
        } else {
            path.with_extension(format!("z{:02}", i + 1))
        };
        let mut part = tempfile::NamedTempFile::new_in(volumes::parent(path))?;
        let mut len = w[1] - w[0];
        if i == 0 && prefix != 0 {
            part.write_all(b"PK\x07\x08")?;
            len -= 4;
        }
        copy_bytes(&mut bytes, part.as_file_mut(), len, p)?;
        part.as_file().sync_all()?;
        pending.push((part.into_temp_path(), name));
    }
    pending.reverse();
    volumes::publish(pending, p)
}
