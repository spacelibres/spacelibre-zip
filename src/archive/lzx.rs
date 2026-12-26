//! Amiga LZX 1.x, distinct from Microsoft's CAB/WIM bitstream.
use super::{
    extended::{Mode, other},
    *,
};
use amiga_lzx::{
    DateTime, EntryAttrs,
    block::BlockWriter,
    constants::{BLOCK_TOKEN_LIMIT, LEVEL_MAX, LEVEL_NORMAL, LEVEL_QUICK, LevelParams},
    lz77,
};
use std::io::{BufWriter, Seek, SeekFrom};
use unarc_rs::lzx::{LzxArchive, PackMode};

const LIMIT: u64 = 256 << 20;
const CHUNK: usize = 256 << 10;
const INFO: [u8; 10] = *b"LZX\0\x0c\0\x0a\x04\0\0";

fn encode_name(e: &Entry) -> Result<Vec<u8>> {
    let mut name = e
        .name
        .chars()
        .map(|c| u8::try_from(c).map_err(|_| Error::LatinOnly(e.name.clone())))
        .collect::<Result<Vec<_>>>()?;
    if e.dir {
        name.push(b'/');
    }
    if name.len() > 255 {
        return Err(Error::Limit);
    }
    Ok(name)
}

// Reset the match finder per chunk to bound memory and cancellation latency.
// Keep one bit writer and one set of Huffman tree deltas for the whole entry.
fn compress(
    out: &mut File,
    input: &mut impl Read,
    mut left: u64,
    level: &LevelParams,
    buf: &mut [u8],
    p: &Progress,
) -> Result<u32> {
    let mut crc = crc32fast::Hasher::new();
    let mut stream = BlockWriter::new(BufWriter::new(out));
    while left > 0 {
        p.check()?;
        let n = left.min(buf.len() as u64) as usize;
        let chunk = &mut buf[..n];
        input.read_exact(chunk)?;
        crc.update(chunk);
        let tokens = lz77::encode(chunk, level);
        for block in tokens.chunks(BLOCK_TOKEN_LIMIT) {
            p.check()?;
            stream.write_block(block).map_err(other)?;
        }
        left -= n as u64;
    }
    stream.finish().map_err(other)?.0.flush()?;
    Ok(crc.finalize())
}

fn store(
    out: &mut File,
    input: &mut impl Read,
    mut left: u64,
    buf: &mut [u8],
    p: &Progress,
) -> Result<u32> {
    let mut crc = crc32fast::Hasher::new();
    while left > 0 {
        p.check()?;
        let n = left.min(buf.len() as u64) as usize;
        input.read_exact(&mut buf[..n])?;
        crc.update(&buf[..n]);
        out.write_all(&buf[..n])?;
        left -= n as u64;
    }
    Ok(crc.finalize())
}

pub(super) fn write(
    out: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    level: i64,
    p: &Progress,
) -> Result<()> {
    let settings = match level {
        0 => None,
        1 => Some(LEVEL_QUICK),
        6 => Some(LEVEL_NORMAL),
        9 => Some(LEVEL_MAX),
        _ => return Err(Error::Unsupported),
    };
    let mut buf = vec![0; CHUNK];
    out.write_all(&INFO)?;
    // unar treats explicit "parent/" records as empty files and then
    // cannot extract parent/child. Let paths imply all nonempty parents.
    let parents: HashSet<_> = entries
        .iter()
        .filter_map(|e| e.name.rsplit_once('/').map(|(parent, _)| parent))
        .collect();
    // Some readers buffer consecutive zero-size members until the next
    // payload. Keep the last payload after any trailing empty records.
    let last = entries.iter().rposition(|e| e.size > 0);
    let order = (0..entries.len()).filter(|&i| Some(i) != last).chain(last);
    for i in order {
        p.check()?;
        let (e, path) = (&entries[i], &paths[i]);
        if e.dir && parents.contains(e.name.as_str()) {
            continue;
        }
        if e.size > LIMIT {
            return Err(Error::Limit);
        }
        let name = encode_name(e)?;
        let mut header = vec![0; 31 + name.len()];
        header[0] = EntryAttrs::default().bits();
        header[2..6].copy_from_slice(&(e.size as u32).to_le_bytes());
        header[10] = 10;
        header[15] = 10;
        let modified = fs::metadata(path)?.modified()?;
        header[18..22].copy_from_slice(&DateTime::from_system_time_clamped(modified).0.pack());
        header[30] = name.len() as u8;
        header[31..].copy_from_slice(&name);
        let start = out.stream_position()?;
        out.write_all(&header)?;
        let data = start + header.len() as u64;
        if !e.dir {
            let mut input = pack::input(path, e, p)?;
            let crc = if let Some(params) = settings.filter(|_| e.size > 64) {
                let crc = compress(out, &mut input, e.size, &params, &mut buf, p)?;
                if out.stream_position()? - data < e.size {
                    header[11] = 2;
                } else {
                    // Do not expand incompressible data. A reread must match
                    // the exact content already charged to the progress meter.
                    out.seek(SeekFrom::Start(data))?;
                    if store(out, input.retry_stored()?, e.size, &mut buf, p)? != crc {
                        return Err(Error::Changed);
                    }
                    out.set_len(data + e.size)?;
                }
                crc
            } else {
                store(out, &mut input, e.size, &mut buf, p)?
            };
            if input.read(&mut [0])? != 0 {
                return Err(Error::Changed);
            }
            header[22..26].copy_from_slice(&crc.to_le_bytes());
        }
        let end = out.stream_position()?;
        header[6..10].copy_from_slice(&((end - data) as u32).to_le_bytes());
        let crc = crc32fast::hash(&header);
        header[26..30].copy_from_slice(&crc.to_le_bytes());
        out.seek(SeekFrom::Start(start))?;
        out.write_all(&header)?;
        out.seek(SeekFrom::Start(end))?;
    }
    Ok(())
}

// The underlying decoder builds a complete group index on open. Bound that
// index before invoking it, and reject dangling groups and partial headers.
fn check_headers(file: &mut File, p: &Progress) -> Result<()> {
    let len = file.metadata()?.len();
    if len > MAX_BYTES + (512 << 20) {
        return Err(Error::Limit);
    }
    let mut input = BufReader::new(file);
    let mut info = [0; 10];
    input.read_exact(&mut info)?;
    if !info.starts_with(b"LZX") {
        return Err(Error::Unsupported);
    }
    let mut remaining = len.checked_sub(10).ok_or(Error::Changed)?;
    let mut entries = 0;
    let mut total = 0u64;
    let mut group = 0u64;
    while remaining > 0 {
        p.check()?;
        entries += 1;
        if entries > MAX_FILES {
            return Err(Error::Limit);
        }
        let mut h = [0; 31];
        input.read_exact(&mut h)?;
        let size = u32::from_le_bytes(h[2..6].try_into().unwrap()) as u64;
        let packed = u32::from_le_bytes(h[6..10].try_into().unwrap()) as u64;
        let meta = u64::from(h[14]) + u64::from(h[30]);
        remaining = remaining
            .checked_sub(31 + meta + packed)
            .ok_or(Error::Changed)?;
        total += size;
        group += size;
        if group > LIMIT || total > MAX_BYTES || packed > LIMIT {
            return Err(Error::Limit);
        }
        input.seek_relative(meta as i64)?;
        let mut payload = input.by_ref().take(packed);
        if packed > 0 {
            if h[11] == 0 && group != packed {
                return Err(Error::Changed);
            }
            // The decoder stops once all requested bytes have been produced.
            // A damaged first block can otherwise advertise more output than
            // the whole group while still returning the correct data CRC.
            if h[11] == 2 {
                let mut bits = amiga_lzx::bitio::BitReader::new(&mut payload);
                match bits.read_bits(3).map_err(other)? {
                    2 => (),
                    3 => {
                        for _ in 0..8 {
                            bits.read_bits(3).map_err(other)?;
                        }
                    }
                    _ => return Err(Error::Changed),
                }
                let mut first = 0;
                for _ in 0..3 {
                    first = (first << 8) | u64::from(bits.read_bits(8).map_err(other)?);
                }
                if first > group {
                    return Err(Error::Changed);
                }
            }
            group = 0;
        }
        let rest = payload.limit();
        input.seek_relative(rest as i64)?;
    }
    if group != 0 {
        return Err(Error::Changed);
    }
    input.rewind()?;
    Ok(())
}

pub(super) fn visit(mut file: File, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    check_headers(&mut file, p)?;
    let mut ar = LzxArchive::new(BufReader::new(file)).map_err(other)?;
    while let Some(h) = ar.get_next_entry().map_err(other)? {
        p.check()?;
        let dir = h.name.ends_with(['/', '\\']);
        let name = portable(if dir {
            &h.name[..h.name.len() - 1]
        } else {
            &h.name
        })?;
        if dir && (h.original_size != 0 || h.crc32 != 0) {
            return Err(Error::Changed);
        }
        let e = Entry {
            name,
            dir,
            size: u64::from(h.original_size),
            packed: (!h.merged).then_some(u64::from(h.packed_size)),
            encrypted: false,
        };
        if !dir && mode.wants(&e.name)? {
            if matches!(h.pack_mode, PackMode::Unknown(_)) {
                return Err(Error::Unsupported);
            }
            let bytes = ar.read_with_limit(&h, Some(LIMIT)).map_err(other)?;
            mode.entry(e, &mut bytes.as_slice())?;
        } else {
            mode.entry(e, &mut io::empty())?;
        }
    }
    Ok(())
}
