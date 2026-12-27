//! Hyper ST (stored) and HP (adaptive Huffman). Per-entry checksums cover
//! packed data. There is no archive-wide header, count or trailing directory.
use super::{extended::Mode, *};
use std::io::{Seek, SeekFrom};
mod codec;

const ATTEMPT: u64 = 16 << 20;
const HEADER: usize = 22;

#[derive(Default)]
struct Checksum(u32);
impl Checksum {
    fn update(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = self.0.wrapping_add(u32::from(b)).rotate_left(1);
        }
    }
}
struct Checked<R> {
    source: R,
    sum: Checksum,
}
impl<R: Read> Read for Checked<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.source.read(buf)?;
        self.sum.update(&buf[..n]);
        Ok(n)
    }
}

pub(super) fn write(
    out: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    p: &Progress,
) -> Result<()> {
    if entries.is_empty() {
        return Err(Error::Changed);
    }
    for (entry, path) in entries.iter().zip(paths) {
        p.check()?;
        dos::check(entry, Error::HypName)?;
        let mut input = pack::input(path, entry, p)?;
        let mut header = [0; HEADER];
        header[..4].copy_from_slice(b"\x1aST\x25");
        header[8..12].copy_from_slice(&(entry.size as u32).to_le_bytes());
        header[12..16].copy_from_slice(&dos::timestamp(path)?);
        header[20] = 32;
        header[21] = entry.name.len() as u8;
        let offset = out.stream_position()?;
        out.write_all(&header)?;
        out.write_all(entry.name.as_bytes())?;
        let start = out.stream_position()?;
        let mut sum = Checksum::default();
        if (5..=ATTEMPT).contains(&entry.size) {
            let mut data = Vec::with_capacity(entry.size as usize);
            input.read_to_end(&mut data)?;
            if data.len() as u64 != entry.size {
                return Err(Error::Changed);
            }
            let packed = codec::encode(&data, p)?;
            let payload = if !packed.is_empty() && packed.len() < data.len() {
                header[1..3].copy_from_slice(b"HP");
                &packed
            } else {
                &data
            };
            sum.update(payload);
            out.write_all(payload)?;
        } else {
            dos::blocks(&mut input, entry.size, p, |block| {
                sum.update(block);
                out.write_all(block)
            })?;
        }
        let end = out.stream_position()?;
        if end > dos::LIMIT {
            return Err(Error::Limit);
        }
        header[4..8].copy_from_slice(&((end - start) as u32).to_le_bytes());
        header[16..20].copy_from_slice(&sum.0.to_le_bytes());
        out.seek(SeekFrom::Start(offset))?;
        out.write_all(&header)?;
        out.seek(SeekFrom::Start(end))?;
    }
    Ok(())
}

pub(super) fn visit(file: File, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    let end = file.metadata()?.len();
    if end > dos::LIMIT {
        return Err(Error::Limit);
    }
    if end == 0 {
        return Err(Error::Changed);
    }
    let mut input = BufReader::new(file);
    while input.stream_position()? < end {
        p.check()?;
        let mut h = [0; HEADER];
        input.read_exact(&mut h)?;
        let hp = match &h[..3] {
            b"\x1aST" => false,
            b"\x1aHP" => true,
            _ => return Err(Error::Changed),
        };
        if !matches!(h[3],0x20..=0x29|0x30..=0x39|0x40..=0x49) || h[20] & 0x18 != 0 {
            return Err(Error::Unsupported);
        }
        let number = |i: usize| u32::from_le_bytes(h[i..i + 4].try_into().unwrap());
        let packed = u64::from(number(4));
        let size = u64::from(number(8));
        let expected = number(16);
        if size > dos::LIMIT {
            return Err(Error::Limit);
        }
        if h[21] == 0
            || (!hp && packed != size)
            || (hp && packed < 2)
            || input.stream_position()? + u64::from(h[21]) + packed > end
        {
            return Err(Error::Changed);
        }
        let mut raw = vec![0; h[21] as usize];
        input.read_exact(&mut raw)?;
        let name = portable(std::str::from_utf8(&raw).map_err(|_| Error::Unsupported)?)?;
        let entry = Entry {
            name,
            dir: false,
            size,
            packed: Some(packed),
            encrypted: false,
        };
        if !mode.wants(&entry.name)? {
            input.seek_relative(packed as i64)?;
            mode.entry(entry, &mut io::empty())?;
        } else if hp {
            let mut buf = vec![0; packed as usize];
            let mut sum = Checksum::default();
            for block in buf.chunks_mut(65536) {
                p.check()?;
                input.read_exact(block)?;
                sum.update(block);
            }
            if sum.0 != expected {
                return Err(Error::Changed);
            }
            let bytes = codec::decode(&buf, h[3], size as usize, p)?;
            mode.entry(entry, &mut bytes.as_slice())?;
        } else {
            let mut data = Checked {
                source: input.by_ref().take(size),
                sum: Checksum::default(),
            };
            mode.entry(entry, &mut data)?;
            if data.source.limit() != 0 || data.sum.0 != expected {
                return Err(Error::Changed);
            }
        }
    }
    Ok(())
}
