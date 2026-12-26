//! Standard CPCEMU DSK and extended DSK, normal 512-byte sectors.
//! Keep sector validation independent from filesystem interpretation.
use super::*;
use crate::archive::extended::Mode;
use std::collections::BTreeMap;

const STANDARD: &[u8; 34] = b"MV - CPCEMU Disk-File\r\nDisk-Info\r\n";
const EXTENDED: &[u8; 34] = b"EXTENDED CPC DSK File\r\nDisk-Info\r\n";
const TRACK: &[u8; 12] = b"Track-Info\r\n";
const TRACK_BYTES: usize = 9 * SECTOR;

pub(super) fn write(out: &mut File, raw: &[u8], extended: bool, p: &Progress) -> Result<()> {
    let (tracks, rest) = raw.as_chunks::<TRACK_BYTES>();
    if tracks.len() != 160 || !rest.is_empty() {
        return Err(Error::Changed);
    }
    let mut h = [0; 256];
    h[..34].copy_from_slice(if extended { EXTENDED } else { STANDARD });
    h[34..48].copy_from_slice(b"SpaceLibre ZIP");
    h[48..50].copy_from_slice(&[80, 2]);
    if extended {
        h[52..52 + 160].fill(19);
    } else {
        h[50..52].copy_from_slice(&0x1300u16.to_le_bytes());
    }
    let mut dst = io::BufWriter::new(out);
    dst.write_all(&h)?;
    for (i, data) in tracks.iter().enumerate() {
        p.check()?;
        let c = (i / 2) as u8;
        let side = (i % 2) as u8;
        let mut t = [0; 256];
        t[..12].copy_from_slice(TRACK);
        t[16..24].copy_from_slice(&[c, side, 0, 0, 2, 9, 0x50, 0xe5]);
        for s in 0..9 {
            let start = 24 + s * 8;
            t[start..start + 4].copy_from_slice(&[c, side, s as u8 + 1, 2]);
            if extended {
                t[start + 6..start + 8].copy_from_slice(&512u16.to_le_bytes());
            }
        }
        dst.write_all(&t)?;
        dst.write_all(data)?;
    }
    dst.flush()?;
    Ok(())
}

fn word(bytes: &[u8]) -> usize {
    u16::from_le_bytes([bytes[0], bytes[1]]) as usize
}

// FAT12 returns a flat image for the shared FAT reader. CP/M directories
// use allocation blocks and 128-byte records, so they are visited directly.
pub(super) fn decode(mut src: &[u8], p: &Progress, mode: &mut Mode<'_>) -> Result<Option<Vec<u8>>> {
    let h = take(&mut src, 256)?;
    let extended = if h.starts_with(EXTENDED) {
        true
    } else if h.starts_with(STANDARD) {
        false
    } else {
        return Err(Error::Unsupported);
    };
    let cyl = h[48] as usize;
    let sides = h[49] as usize;
    if !(1..=MAX_TRACKS).contains(&cyl) || !(1..=2).contains(&sides) {
        return Err(Error::Unsupported);
    }
    let mut raw = Vec::new();
    let mut spt = 0;
    let mut first = 0;
    for i in 0..cyl * sides {
        p.check()?;
        let len = if extended {
            usize::from(h[52 + i]) * 256
        } else {
            word(&h[50..])
        };
        if len == 0 {
            return Err(Error::Unsupported);
        }
        let mut track = take(&mut src, len)?;
        let t = take(&mut track, 256)?;
        let count = usize::from(t[21]);
        if !t.starts_with(TRACK)
            || t[16] as usize != i / sides
            || t[17] as usize != i % sides
            || t[20] != 2
            || !(1..=29).contains(&count)
            || track.len() != count * SECTOR
            || (i > 0 && count != spt)
        {
            return Err(Error::Changed);
        }
        spt = count;
        let start = raw.len();
        raw.resize(start + spt * SECTOR, 0);
        let mut seen = [false; 29];
        for info in t[24..24 + spt * 8].as_chunks::<8>().0 {
            if info[..2] != t[16..18]
                || info[3] != 2
                || info[4] != 0
                || info[5] != 0
                || extended && word(&info[6..]) != SECTOR
            {
                return Err(Error::Changed);
            }
            if first == 0 {
                first = match info[2] {
                    1..=29 => 1,
                    0xc1..=0xc9 => 0xc1,
                    _ => return Err(Error::Unsupported),
                };
            }
            let slot = info[2].checked_sub(first).ok_or(Error::Changed)? as usize;
            if slot >= spt || seen[slot] {
                return Err(Error::Changed);
            }
            seen[slot] = true;
            let offset = start + slot * SECTOR;
            raw[offset..offset + SECTOR].copy_from_slice(take(&mut track, SECTOR)?);
        }
    }
    if !src.is_empty() {
        return Err(Error::Changed);
    }
    if (cyl, sides, spt) == (40, 1, 9) {
        if first == 0xc1 {
            cpm(&raw, false, p, mode)?;
            return Ok(None);
        }
        if raw.starts_with(&[0, 0, 40, 9, 2, 1, 3, 2]) {
            cpm(&raw[TRACK_BYTES..], true, p, mode)?;
            return Ok(None);
        }
    }
    if first != 1 || word(&raw[24..]) != spt || word(&raw[26..]) != sides {
        return Err(Error::Unsupported);
    }
    Ok(Some(raw))
}

fn filename(slot: &[u8]) -> Result<String> {
    let mut bytes = [0u8; 11];
    for (b, c) in bytes.iter_mut().zip(&slot[1..12]) {
        *b = c & 0x7f;
        if !(32..127).contains(b) || matches!(*b, b'.' | b'/' | b'\\') {
            return Err(Error::Changed);
        }
    }
    let name = std::str::from_utf8(&bytes).map_err(|_| Error::Changed)?;
    let (base, ext) = name.split_at(8);
    let (base, ext) = (base.trim_end(), ext.trim_end());
    if base.is_empty() {
        return Err(Error::Changed);
    }
    let name = if ext.is_empty() {
        base.to_owned()
    } else {
        format!("{base}.{ext}")
    };
    portable(&name)
}

// Keep native program headers so the resulting files retain load/entry
// addresses. Headerless files have only a record count: never guess an EOF.
fn file_len(data: &[u8], plus: bool) -> Result<usize> {
    if data.len() < 128 {
        return Ok(data.len());
    }
    let len = if plus && data.starts_with(b"PLUS3DOS\x1a") {
        if data[..127].iter().copied().fold(0u8, u8::wrapping_add) != data[127] {
            return Err(Error::Changed);
        }
        u32::from_le_bytes(data[11..15].try_into().unwrap()) as usize
    } else if !plus
        && data[..67].iter().map(|b| usize::from(*b)).sum::<usize>() == word(&data[67..])
        && word(&data[67..]) != 0
    {
        128 + word(&data[64..]) + (usize::from(data[66]) << 16)
    } else {
        return Ok(data.len());
    };
    if !(128..=data.len()).contains(&len) || data.len() - len > 128 {
        return Err(Error::Changed);
    }
    Ok(len)
}

fn cpm(volume: &[u8], plus: bool, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    let mut extents = BTreeMap::<String, BTreeMap<u8, Vec<u8>>>::new();
    let mut allocated = vec![false; volume.len() / 1024];
    for slot in volume[..2048].as_chunks::<32>().0 {
        p.check()?;
        if slot[0] == 0xe5 {
            continue;
        }
        // Only user zero. No implicit merging across CP/M users.
        if slot[0] != 0 || slot[12] >= 32 || slot[13] != 0 || slot[14] != 0 || slot[15] > 128 {
            return Err(Error::Unsupported);
        }
        let name = filename(slot)?;
        let records = slot[15] as usize;
        let blocks = records.div_ceil(8);
        if slot[16 + blocks..].iter().any(|b| *b != 0) {
            return Err(Error::Changed);
        }
        let mut buf = Vec::with_capacity(blocks * 1024);
        for &block in &slot[16..16 + blocks] {
            let id = usize::from(block);
            if id < 2 || id >= allocated.len() || allocated[id] {
                return Err(Error::Changed);
            }
            allocated[id] = true;
            buf.extend_from_slice(&volume[id * 1024..(id + 1) * 1024]);
        }
        buf.truncate(records * 128);
        if extents
            .entry(name)
            .or_default()
            .insert(slot[12], buf)
            .is_some()
        {
            return Err(Error::Changed);
        }
    }
    for (name, parts) in extents {
        p.check()?;
        let mut data = Vec::new();
        for (n, (extent, bytes)) in parts.into_iter().enumerate() {
            if extent as usize != n || data.len() != n * 16384 {
                return Err(Error::Changed);
            }
            data.extend_from_slice(&bytes);
        }
        let size = file_len(&data, plus)?;
        let e = Entry {
            name,
            dir: false,
            size: size as u64,
            packed: None,
            encrypted: false,
        };
        mode.entry(e, &mut &data[..size])?;
    }
    Ok(())
}
