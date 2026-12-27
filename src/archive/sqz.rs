//! HLSQZ v1, little-endian DOS timestamps.
use super::{
    dos::Checked,
    extended::{Mode, other},
    *,
};
use std::io::{Cursor, Seek, SeekFrom};
use unarc_rs::sqz::{file_header::FileHeader, sqz_archive::SqzArchive};
mod decode;
mod method;

const HEADER: &[u8; 8] = b"HLSQZ1\0\x03";
const TRAILER: &[u8] = b"\x03\x05\0HLSQZ\0";
const COMPRESS_LIMIT: u64 = 16 << 20;

fn sum(bytes: &[u8]) -> u8 {
    bytes.iter().copied().fold(0, u8::wrapping_add)
}

pub(super) fn write(
    out: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    p: &Progress,
) -> Result<()> {
    out.write_all(HEADER)?;
    for (e, path) in entries.iter().zip(paths) {
        p.check()?;
        dos::check(e, Error::SqzName)?;
        let mut input = pack::input(path, e, p)?;
        let offset = out.stream_position()?;
        let mut header = vec![0; 20];
        header.extend(e.name.as_bytes());
        out.write_all(&header)?;
        let crc = if e.size <= COMPRESS_LIMIT {
            let mut bytes = Vec::with_capacity(e.size as usize);
            input.read_to_end(&mut bytes)?;
            if bytes.len() as u64 != e.size {
                return Err(Error::Changed);
            }
            let packed = if e.size > 64 {
                method::compress(&bytes, p)?
            } else {
                Vec::new()
            };
            if !packed.is_empty() && packed.len() < bytes.len() {
                header[2] = 1;
                out.write_all(&packed)?;
            } else {
                out.write_all(&bytes)?;
            }
            crc32fast::hash(&bytes)
        } else {
            let mut checked = Checked {
                source: input,
                hash: crc32fast::Hasher::new(),
            };
            if io::copy(&mut checked, out)? != e.size {
                return Err(Error::Changed);
            }
            checked.hash.finalize()
        };
        let end = out.stream_position()?;
        if end + TRAILER.len() as u64 > dos::LIMIT {
            return Err(Error::Limit);
        }
        let size = (end - offset - header.len() as u64) as u32;
        header[3..7].copy_from_slice(&size.to_le_bytes());
        header[7..11].copy_from_slice(&(e.size as u32).to_le_bytes());
        header[11..15].copy_from_slice(&dos::timestamp(path)?);
        header[15] = 32;
        header[16..20].copy_from_slice(&crc.to_le_bytes());
        header[0] = (header.len() - 2) as u8;
        header[1] = sum(&header[2..]);
        out.seek(SeekFrom::Start(offset))?;
        out.write_all(&header)?;
        out.seek(SeekFrom::Start(end))?;
    }
    out.write_all(TRAILER)?;
    Ok(())
}

pub(super) fn visit(file: File, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    let end = file.metadata()?.len();
    if end > dos::LIMIT {
        return Err(Error::Limit);
    }
    let mut input = BufReader::new(file);
    let mut header = [0; 8];
    input.read_exact(&mut header)?;
    if &header[..6] != b"HLSQZ1" || header[7] != 3 {
        return Err(Error::Unsupported);
    }
    // Iterate instead of recursively following comment blocks. No password
    // metadata, unchecked entry sizes or foreign names reach the bit decoder.
    loop {
        p.check()?;
        let mut tag = [0; 1];
        input.read_exact(&mut tag)?;
        match tag[0] {
            0 => break,
            1 => {
                let mut comment = [0; 9];
                input.read_exact(&mut comment)?;
                input.seek_relative(i64::from(u16::from_le_bytes([comment[2], comment[3]])))?;
                continue;
            }
            3 => {
                let mut tail = [0; 8];
                input.read_exact(&mut tail)?;
                if tail != TRAILER[1..] {
                    return Err(Error::Changed);
                }
                break;
            }
            2 | 4..=18 => return Err(Error::Unsupported),
            _ => (),
        }
        let mut raw = [0; 256];
        let raw = &mut raw[..tag[0] as usize + 1];
        input.read_exact(raw)?;
        if raw[0] != sum(&raw[1..]) {
            return Err(Error::Changed);
        }
        let h = FileHeader::load_from(raw).map_err(other)?;
        if h.flags > 4 || h.attribute & 0x18 != 0 || !raw[19..].is_ascii() {
            return Err(Error::Unsupported);
        }
        let packed = u64::from(h.compressed_size);
        let size = u64::from(h.original_size);
        if size > dos::LIMIT {
            return Err(Error::Limit);
        }
        if packed + input.stream_position()? > end
            || (h.method == 0 && size != packed)
            || (h.method != 0 && (size == 0 || packed == 0))
        {
            return Err(Error::Changed);
        }
        let e = Entry {
            name: portable(&h.name)?,
            dir: false,
            size,
            packed: Some(packed),
            encrypted: false,
        };
        if !mode.wants(&e.name)? {
            input.seek_relative(packed as i64)?;
            mode.entry(e, &mut io::empty())?;
        } else if h.method == 0 {
            let mut data = Checked {
                source: input.by_ref().take(size),
                hash: crc32fast::Hasher::new(),
            };
            mode.entry(e, &mut data)?;
            if data.source.limit() != 0 || data.hash.finalize() != h.crc32 {
                return Err(Error::Changed);
            }
        } else if h.method == 1 {
            let mut buf = vec![0; packed as usize];
            input.read_exact(&mut buf)?;
            let bytes = decode::expand(&buf, size as usize, p)?;
            if crc32fast::hash(&bytes) != h.crc32 {
                return Err(Error::Changed);
            }
            mode.entry(e, &mut bytes.as_slice())?;
        } else {
            // The public unarc-rs bit decoder is behind SqzArchive::read.
            // Give it exactly this payload and the fixed container header.
            let mut buf = vec![0; 8 + packed as usize];
            buf[..8].copy_from_slice(HEADER);
            input.read_exact(&mut buf[8..])?;
            let mut decoder = SqzArchive::new(Cursor::new(buf)).map_err(other)?;
            let data = decoder.read(&h).map_err(other)?;
            if data.len() as u64 != size || crc32fast::hash(&data) != h.crc32 {
                return Err(Error::Changed);
            }
            mode.entry(e, &mut data.as_slice())?;
        }
    }
    if input.stream_position()? != end {
        return Err(Error::Changed);
    }
    Ok(())
}
