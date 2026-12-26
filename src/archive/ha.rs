//! HA v2 headers. CPY, ASC, HSC and directory entries.
use super::{extended::Mode, *};
use std::io::{BufRead, Seek};
mod asc;
mod coding;
mod hsc;

const LIMIT: u64 = 256 << 20;
const ENCODE_LIMIT: u64 = 16 << 20;
const COMPARE_LIMIT: u64 = 4 << 20;

struct Checked<R> {
    source: R,
    hash: crc32fast::Hasher,
}
impl<R: Read> Read for Checked<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.source.read(buf)?;
        self.hash.update(&buf[..n]);
        Ok(n)
    }
}

pub(super) fn write(
    out: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    level: i64,
    force_hsc: bool,
    p: &Progress,
) -> Result<()> {
    let count = u16::try_from(entries.len()).map_err(|_| Error::Limit)?;
    let depth = match level {
        0 => 0,
        1 => 1,
        6 => 8,
        9 => 64,
        _ => return Err(Error::Unsupported),
    };
    out.write_all(b"HA")?;
    out.write_all(&count.to_le_bytes())?;
    for (e, path) in entries.iter().zip(paths) {
        p.check()?;
        if !e.name.is_ascii() {
            return Err(Error::HaName(e.name.clone()));
        }
        if e.name.len() > 255 || e.size > LIMIT || (force_hsc && e.size > ENCODE_LIMIT) {
            return Err(Error::Limit);
        }
        let mut bytes = Vec::new();
        let attempt = if force_hsc {
            e.size != 0
        } else {
            depth > 0 && (4..=ENCODE_LIMIT).contains(&e.size)
        };
        if attempt {
            let mut input = pack::input(path, e, p)?;
            bytes.resize(e.size as usize, 0);
            input.read_exact(&mut bytes)?;
            if input.read(&mut [0])? != 0 {
                return Err(Error::Changed);
            }
        }
        let mut method = if e.dir { 14 } else { 0 };
        let mut compressed = None;
        if attempt && !force_hsc {
            compressed = asc::encode(&bytes, depth, p)?;
            if compressed.is_some() {
                method = 1
            }
        }
        if attempt && (force_hsc || (level == 9 && e.size <= COMPARE_LIMIT)) {
            let bound = if force_hsc {
                usize::MAX
            } else {
                compressed.as_ref().map_or(bytes.len(), Vec::len)
            };
            if let Some(best) = hsc::encode(&bytes, bound, p)? {
                method = 2;
                compressed = Some(best);
            }
        }
        let payload = compressed.as_deref().unwrap_or(&bytes);
        let seconds = fs::metadata(path)?
            .modified()?
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            .min(u32::MAX as u64);
        out.write_all(&[0x20 | method])?;
        let packed = if attempt {
            payload.len() as u32
        } else {
            e.size as u32
        };
        out.write_all(&packed.to_le_bytes())?;
        out.write_all(&(e.size as u32).to_le_bytes())?;
        let checksum = out.stream_position()?;
        out.write_all(&crc32fast::hash(&bytes).to_le_bytes())?;
        out.write_all(&(seconds as u32).to_le_bytes())?;
        let (parent, name) = e.name.rsplit_once('/').unwrap_or(("", &e.name));
        for component in parent.split('/').filter(|s| !s.is_empty()) {
            out.write_all(component.as_bytes())?;
            out.write_all(&[255])?;
        }
        out.write_all(&[0])?;
        out.write_all(name.as_bytes())?;
        out.write_all(&[0, 2, 1, if e.dir { 16 } else { 32 }])?;
        if attempt || e.dir {
            out.write_all(payload)?;
        } else {
            let mut input = Checked {
                source: pack::input(path, e, p)?,
                hash: crc32fast::Hasher::new(),
            };
            if io::copy(&mut input, out)? != e.size {
                return Err(Error::Changed);
            }
            let end = out.stream_position()?;
            out.seek(io::SeekFrom::Start(checksum))?;
            out.write_all(&input.hash.finalize().to_le_bytes())?;
            out.seek(io::SeekFrom::Start(end))?;
        }
    }
    Ok(())
}

fn component(input: &mut impl BufRead) -> Result<Vec<u8>> {
    let mut bytes = vec![];
    input.take(4097).read_until(0, &mut bytes)?;
    if bytes.pop() != Some(0) {
        return Err(Error::Changed);
    }
    Ok(bytes)
}
fn path(input: &mut impl BufRead) -> Result<String> {
    let mut parent = component(input)?;
    let name = component(input)?;
    if name.is_empty() || name.iter().any(|v| matches!(v, b'/' | b'\\' | 255)) {
        return Err(Error::Unsafe("HA".into()));
    }
    for b in &mut parent {
        if *b == 255 {
            *b = b'/'
        }
    }
    if !parent.is_empty() && !parent.ends_with(b"/") {
        parent.push(b'/')
    }
    parent.extend(name);
    let raw = String::from_utf8(parent).map_err(|_| Error::Unsupported)?;
    portable(&raw)
}

pub(super) fn visit(file: File, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    let end = file.metadata()?.len();
    let mut input = BufReader::new(file);
    let mut start = [0; 4];
    input.read_exact(&mut start)?;
    if &start[..2] != b"HA" {
        return Err(Error::Unsupported);
    }
    let count = u16::from_le_bytes([start[2], start[3]]);
    for _ in 0..count {
        p.check()?;
        let mut h = [0; 17];
        input.read_exact(&mut h)?;
        let method = h[0] & 15;
        if h[0] >> 4 > 2 || !matches!(method, 0 | 1 | 2 | 14) {
            return Err(Error::Unsupported);
        }
        let packed = u32::from_le_bytes(h[1..5].try_into().unwrap()) as u64;
        let size = u32::from_le_bytes(h[5..9].try_into().unwrap()) as u64;
        let crc = u32::from_le_bytes(h[9..13].try_into().unwrap());
        let name = path(&mut input)?;
        let mut machine = [0; 1];
        input.read_exact(&mut machine)?;
        input.seek_relative(i64::from(machine[0]))?;
        if size > LIMIT || packed > LIMIT {
            return Err(Error::Limit);
        }
        let dir = method == 14;
        if (dir && (size != 0 || packed != 0 || crc != 0))
            || (method == 0 && size != packed)
            || (matches!(method, 1 | 2) && packed < 2)
            || input.stream_position()?.saturating_add(packed) > end
        {
            return Err(Error::Changed);
        }
        let e = Entry {
            name,
            dir,
            size,
            packed: Some(packed),
            encrypted: false,
        };
        if !dir && mode.wants(&e.name)? {
            if method == 0 {
                let mut data = Checked {
                    source: input.by_ref().take(size),
                    hash: crc32fast::Hasher::new(),
                };
                mode.entry(e, &mut data)?;
                if data.source.limit() != 0 || data.hash.finalize() != crc {
                    return Err(Error::Changed);
                }
                continue;
            }
            let mut raw = vec![0; packed as usize];
            input.read_exact(&mut raw)?;
            let data = match method {
                1 => asc::decode(&raw, size as usize, p)?,
                2 => hsc::decode(&raw, size as usize, p)?,
                _ => return Err(Error::Unsupported),
            };
            if data.len() as u64 != size || crc32fast::hash(&data) != crc {
                return Err(Error::Changed);
            }
            mode.entry(e, &mut data.as_slice())?;
        } else {
            input.seek_relative(packed as i64)?;
            mode.entry(e, &mut io::empty())?;
        }
    }
    if input.stream_position()? != end {
        return Err(Error::Changed);
    }
    Ok(())
}
