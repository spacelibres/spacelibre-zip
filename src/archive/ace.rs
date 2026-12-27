//! Non-solid ACE 1.0, 32-bit entries with DOS paths and CRCs.
use super::*;
use std::io::{Seek, SeekFrom};
mod encode;

const COMPRESS_LIMIT: u64 = 16 << 20;
const MAGIC: &[u8] = b"**ACE**";

fn header(out: &mut File, data: &[u8]) -> Result<()> {
    let crc = !crc32fast::hash(data) as u16;
    out.write_all(&crc.to_le_bytes())?;
    out.write_all(&(data.len() as u16).to_le_bytes())?;
    out.write_all(data)?;
    Ok(())
}
fn date(path: &Path) -> Result<[u8; 4]> {
    let [a, b, c, d] = dos::timestamp(path)?;
    Ok([c, d, a, b])
}

pub(super) fn write(
    out: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    level: i64,
    p: &Progress,
) -> Result<()> {
    let mut main = [0u8; 26];
    main[3..10].copy_from_slice(MAGIC);
    main[10..12].copy_from_slice(&[10, 10]);
    if let Some(first) = paths.first() {
        main[14..18].copy_from_slice(&date(first)?);
    }
    header(out, &main)?;
    for (e, path) in entries.iter().zip(paths) {
        p.check()?;
        if !e.name.is_ascii() || e.name.len() > 255 {
            return Err(Error::AceName(e.name.clone()));
        }
        if e.size > dos::LIMIT {
            return Err(Error::Limit);
        }
        let mut h = vec![0u8; 31];
        h[0] = 1;
        h[1] = 1;
        h[7..11].copy_from_slice(&(e.size as u32).to_le_bytes());
        h[11..15].copy_from_slice(&date(path)?);
        h[15] = if e.dir { 0x10 } else { 0x20 };
        h[29..31].copy_from_slice(&(e.name.len() as u16).to_le_bytes());
        h.extend(e.name.replace('/', "\\").as_bytes());
        let at = out.stream_position()?;
        out.seek(SeekFrom::Current(4 + h.len() as i64))?;
        let mut sum = u32::MAX;
        if !e.dir {
            let mut src = dos::Checked {
                source: pack::input(path, e, p)?,
                hash: crc32fast::Hasher::new(),
            };
            if level > 0 && (64..=COMPRESS_LIMIT).contains(&e.size) {
                let mut raw = Vec::with_capacity(e.size as usize);
                src.read_to_end(&mut raw)?;
                let packed = encode::compress(&raw, level, p)?;
                if !packed.is_empty() && packed.len() < raw.len() {
                    h[23] = 1;
                    h[24] = match level {
                        1..=3 => 1,
                        4..=7 => 3,
                        _ => 5,
                    };
                    h[25] = 2; // 2^(10+2) bytes of history
                    out.write_all(&packed)?;
                } else {
                    out.write_all(&raw)?;
                }
            } else {
                io::copy(&mut src, out)?;
            }
            sum = !src.hash.finalize();
        }
        let end = out.stream_position()?;
        if end > dos::LIMIT {
            return Err(Error::Limit);
        }
        let packed = end - at - 4 - h.len() as u64;
        h[3..7].copy_from_slice(&(packed as u32).to_le_bytes());
        h[19..23].copy_from_slice(&sum.to_le_bytes());
        out.seek(SeekFrom::Start(at))?;
        header(out, &h)?;
        out.seek(SeekFrom::Start(end))?;
    }
    Ok(())
}

// Validate variable-length fields and payload extents before the legacy
// decoder sees them. Never let a partial final header look like a clean EOF.
fn validate(file: &mut File, p: &Progress) -> Result<()> {
    let size = file.metadata()?.len();
    if size > dos::LIMIT {
        return Err(Error::Limit);
    }
    let mut prefix = vec![0; size.min(512 << 10) as usize];
    file.read_exact(&mut prefix)?;
    let mut at = prefix
        .windows(7)
        .position(|w| w == MAGIC)
        .and_then(|x| x.checked_sub(7))
        .ok_or(Error::Changed)? as u64;
    let mut main = true;
    let mut count = 0;
    while at < size {
        p.check()?;
        count += 1;
        if count > MAX_FILES + 1 {
            return Err(Error::Limit);
        }
        file.seek(SeekFrom::Start(at))?;
        let mut start = [0; 4];
        file.read_exact(&mut start)?;
        let n = u16::from_le_bytes([start[2], start[3]]) as usize;
        if n < 3 {
            return Err(Error::Changed);
        }
        let mut data = vec![0; n];
        file.read_exact(&mut data)?;
        if !crc32fast::hash(&data) as u16 != u16::from_le_bytes([start[0], start[1]]) {
            return Err(Error::Changed);
        }
        at += 4 + n as u64;
        let flags = u16::from_le_bytes([data[1], data[2]]);
        if main {
            if data[0] != 0 || n < 26 || flags & 1 != 0 {
                return Err(Error::Changed);
            }
            if flags & (0x1000 | 8) != 0 && (n < 27 || n < 27 + data[26] as usize) {
                return Err(Error::Changed);
            }
            main = false;
            continue;
        }
        let wide = flags & 4 != 0;
        if data[0] == 1 {
            let pos = if wide { 37 } else { 29 };
            if flags & 1 == 0 || n < pos + 2 {
                return Err(Error::Changed);
            }
            let len = u16::from_le_bytes([data[pos], data[pos + 1]]) as usize;
            if len == 0 || n < pos + 2 + len {
                return Err(Error::Changed);
            }
            let name = &data[pos + 2..pos + 2 + len];
            if name.contains(&0) {
                return Err(Error::Changed);
            }
        }
        if flags & 1 != 0 {
            let len = if wide { 8 } else { 4 };
            let mut val = [0; 8];
            val[..len].copy_from_slice(data.get(3..3 + len).ok_or(Error::Changed)?);
            let add = u64::from_le_bytes(val);
            if add > size - at {
                return Err(Error::Changed);
            }
            at += add;
        }
    }
    file.rewind()?;
    Ok(())
}
pub(super) fn visit(
    mut file: File,
    path: &Path,
    password: &str,
    p: &Progress,
    mode: &mut extended::Mode<'_>,
) -> Result<()> {
    validate(&mut file, p)?;
    extended::legacy(file, &path.with_extension("ace"), password, p, mode)
}
