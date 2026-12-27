//! Shared constraints and byte encodings for DOS archives.
use super::*;

pub(super) const LIMIT: u64 = 256 << 20;

pub(super) struct Checked<R> {
    pub(super) source: R,
    pub(super) hash: crc32fast::Hasher,
}
impl<R: Read> Read for Checked<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.source.read(buf)?;
        self.hash.update(&buf[..n]);
        Ok(n)
    }
}

pub(super) fn check(e: &Entry, invalid: fn(String) -> Error) -> Result<()> {
    if e.dir || e.name.contains('/') {
        return Err(Error::FlatOnly);
    }
    if e.size > LIMIT {
        return Err(Error::Limit);
    }
    let (stem, ext) = e.name.split_once('.').unwrap_or((&e.name, ""));
    if !(1..=8).contains(&stem.len())
        || ext.len() > 3
        || e.name.ends_with('.')
        || !stem
            .bytes()
            .chain(ext.bytes())
            .all(|b| b.is_ascii_alphanumeric() || b"_-!#$%&'()@^~{}".contains(&b))
    {
        return Err(invalid(e.name.clone()));
    }
    Ok(())
}

pub(super) fn timestamp(path: &Path) -> Result<[u8; 4]> {
    let mut header = [0; 4];
    let dt = fs::metadata(path)?
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|d| time::OffsetDateTime::from_unix_timestamp(d.as_secs() as i64).ok());
    if let Some(dt) = dt.filter(|dt| (1980..=2107).contains(&dt.year())) {
        let date = ((dt.year() as u16 - 1980) << 9) | ((dt.month() as u16) << 5) | dt.day() as u16;
        let clock =
            ((dt.hour() as u16) << 11) | ((dt.minute() as u16) << 5) | (dt.second() as u16 / 2);
        header[..2].copy_from_slice(&date.to_le_bytes());
        header[2..].copy_from_slice(&clock.to_le_bytes());
    } else {
        header[..2].copy_from_slice(&33u16.to_le_bytes()); // 1980-01-01
    }
    Ok(header)
}

#[derive(Default)]
pub(super) struct Bits {
    acc: u32,
    used: u8,
    pub(super) size: u64,
}
impl Bits {
    pub(super) fn put(&mut self, dst: &mut impl Write, code: u16, width: u8) -> io::Result<()> {
        self.acc |= u32::from(code) << self.used;
        self.used += width;
        while self.used >= 8 {
            dst.write_all(&[self.acc as u8])?;
            self.acc >>= 8;
            self.used -= 8;
            self.size += 1;
        }
        Ok(())
    }
    pub(super) fn finish(&mut self, dst: &mut impl Write) -> io::Result<()> {
        if self.used > 0 {
            self.put(dst, 0, 8 - self.used)?;
        }
        Ok(())
    }
}

pub(super) fn blocks(
    src: &mut impl Read,
    mut size: u64,
    p: &Progress,
    mut visit: impl FnMut(&[u8]) -> io::Result<()>,
) -> Result<()> {
    let mut buf = [0u8; 65536];
    while size != 0 {
        p.check()?;
        let n = size.min(buf.len() as u64) as usize;
        src.read_exact(&mut buf[..n])?;
        visit(&buf[..n])?;
        size -= n as u64;
    }
    if src.read(&mut [0])? != 0 {
        return Err(Error::Changed);
    }
    Ok(())
}
