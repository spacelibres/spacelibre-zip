//! WIM 0x0e00 solid runs. A solid resource uses a table of sizes, while
//! ordinary (including metadata) resources use offsets excluding chunk zero.
use super::{variants::*, *};
use ms_compress::lzms::{decompress_lzms, encode::LzmsCompressor};
const MAGIC: u64 = 1 << 32;
const BLOCK: usize = 1 << 20;
pub(super) fn stage(f: &mut File, t: &Tree<'_>, i: usize, p: &Progress) -> Result<Resource> {
    let e = &t.entries[i];
    let mut src = pack::input(&t.paths[i], e, p)?;
    let start = f.stream_position()?;
    let mut digest = Sha1::new();
    let mut buf = [0; 65536];
    loop {
        let n = src.read(&mut buf)?;
        if n == 0 {
            break;
        }
        digest.update(&buf[..n]);
        f.write_all(&buf[..n])?;
    }
    Ok(Resource {
        start,
        len: e.size,
        size: 0,
        flags: 16,
        hash: digest.finalize().into(),
        refs: 1,
    })
}
pub(super) fn encode(out: &mut File, mut raw: File, p: &Progress) -> Result<Option<Resource>> {
    let total = raw.metadata()?.len();
    if total == 0 {
        return Ok(None);
    }
    raw.rewind()?;
    let start = out.stream_position()?;
    out.write_all(&total.to_le_bytes())?;
    out.write_all(&(BLOCK as u32).to_le_bytes())?;
    out.write_all(&3u32.to_le_bytes())?;
    let count = total.div_ceil(BLOCK as u64);
    out.seek(SeekFrom::Current((count * 4) as i64))?;
    let mut buf = vec![0; BLOCK.min(total as usize)];
    let mut encoder = LzmsCompressor::new(buf.len().max(4)).map_err(other)?;
    let mut sizes = Vec::with_capacity(count as usize * 4);
    for i in 0..count {
        p.check()?;
        let n = (total - i * BLOCK as u64).min(BLOCK as u64) as usize;
        raw.read_exact(&mut buf[..n])?;
        let packed = encoder.compress(&buf[..n], n - 1).map_err(other)?;
        let bytes = packed.unwrap_or(&buf[..n]);
        sizes.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.write_all(bytes)?;
    }
    let end = out.stream_position()?;
    out.seek(SeekFrom::Start(start + 16))?;
    out.write_all(&sizes)?;
    out.seek(SeekFrom::Start(end))?;
    Ok(Some(Resource {
        start,
        len: end - start,
        size: MAGIC,
        flags: 16,
        hash: [0; 20],
        refs: 1,
    }))
}
fn word(b: &[u8]) -> u64 {
    u32::from_le_bytes(b[..4].try_into().unwrap()) as u64
}
fn chunks(
    f: &mut File,
    out: &mut File,
    size: u64,
    packed: u64,
    chunk: u64,
    solid: bool,
    p: &Progress,
) -> Result<()> {
    if !(4096..=1 << 26).contains(&chunk)
        || !chunk.is_power_of_two()
        || size == 0
        || size > MAX_BYTES
    {
        return Err(Error::Limit);
    }
    let count = size.div_ceil(chunk);
    let width = if !solid && size >= MAGIC { 8 } else { 4 };
    let n = (count - u64::from(!solid)) * width;
    if n >= packed || n > MAX_META {
        return Err(Error::Changed);
    }
    let mut table = vec![0; n as usize];
    f.read_exact(&mut table)?;
    let mut used = 0;
    let mut src = Vec::new();
    let mut dest = Vec::new();
    for i in 0..count {
        p.check()?;
        let at = (i * width) as usize;
        let next = if solid {
            used + word(&table[at..])
        } else if i + 1 == count {
            packed - n
        } else if width == 8 {
            num(&table[at..])
        } else {
            word(&table[at..])
        };
        let plain = (size - i * chunk).min(chunk);
        if next <= used || next > packed - n || next - used > plain {
            return Err(Error::Changed);
        }
        src.resize((next - used) as usize, 0);
        f.read_exact(&mut src)?;
        if next - used == plain {
            out.write_all(&src)?;
        } else {
            dest.resize(plain as usize, 0);
            decompress_lzms(&src, &mut dest).map_err(other)?;
            out.write_all(&dest)?;
        }
        used = next;
    }
    if used != packed - n {
        return Err(Error::Changed);
    }
    Ok(())
}
pub(super) fn normalize(mut f: File, h: Header, p: &Progress, list: bool) -> Result<File> {
    if h[40..44] != [1, 0, 1, 0] {
        return Err(Error::Unsupported);
    }
    let xml = read(&mut f, &h[72..])?;
    let mut source = read(&mut f, &h[48..])?;
    if !source.len().is_multiple_of(50) {
        return Err(Error::Changed);
    }
    let mut result = vec![];
    let mut out = tempfile::tempfile()?;
    out.seek(SeekFrom::Start(HEADER as u64))?;
    let mut entries = source.as_chunks_mut::<50>().0.iter_mut().peekable();
    let mut expanded = 0u64;
    while let Some(b) = entries.peek() {
        p.check()?;
        if b[7] & 16 == 0 {
            let b = entries.next().unwrap();
            if b[7] & 1 != 0 {
                continue;
            }
            seek(&mut f, b)?;
            let start = out.stream_position()?;
            let size = num(&b[16..]);
            if size > MAX_BYTES
                || b[7] & 2 != 0 && size > MAX_META
                || len(b) > MAX_BYTES
                || start + size > MAX_BYTES * 2
                || start + len(b) > MAX_BYTES * 2
            {
                return Err(Error::Limit);
            }
            if list && b[7] & 2 == 0 {
                b[..8].fill(0);
            } else if b[7] & 4 != 0 && h[18] & 8 != 0 {
                chunks(&mut f, &mut out, size, len(b), word(&h[20..]), false, p)?;
                let flags = b[7] & !4;
                b[..8].copy_from_slice(&size.to_le_bytes());
                b[7] = flags;
            } else {
                variants::copy(&mut f, &mut out, b, 1, p)?;
            }
            b[8..16].copy_from_slice(&start.to_le_bytes());
            result.extend_from_slice(b);
            continue;
        }
        let start = out.stream_position()?;
        let mut total = 0;
        let mut blobs = vec![];
        while entries.peek().is_some_and(|r| r[7] & 16 != 0) {
            let r = entries.next().unwrap();
            p.check()?;
            if num(&r[16..]) != MAGIC {
                blobs.push(r);
                continue;
            }
            seek(&mut f, r)?;
            if len(r) < 16 {
                return Err(Error::Changed);
            }
            let mut hdr = [0; 16];
            f.read_exact(&mut hdr)?;
            let size = num(&hdr);
            let chunk = word(&hdr[8..]);
            if word(&hdr[12..]) != 3 {
                return Err(Error::Unsupported);
            }
            if size == 0 || size > MAX_BYTES - expanded || start + total + size > MAX_BYTES * 2 {
                return Err(Error::Limit);
            }
            expanded += size;
            total += size;
            if !list {
                chunks(&mut f, &mut out, size, len(r) - 16, chunk, true, p)?;
            }
        }
        for r in blobs {
            let offset = num(&r[8..]);
            let size = len(r);
            if offset.checked_add(size).is_none_or(|v| v > total) {
                return Err(Error::Changed);
            }
            r[..8].copy_from_slice(&(if list { 0 } else { size }).to_le_bytes());
            r[8..16].copy_from_slice(&(start + offset).to_le_bytes());
            r[16..24].copy_from_slice(&size.to_le_bytes());
            result.extend_from_slice(r);
        }
    }
    finish(&mut out, h, &result, &xml)?;
    Ok(out)
}
