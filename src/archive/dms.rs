//! Amiga Disk Masher. Each of the 80 cylinders is encoded independently.
//! Reset the history at every track boundary so a track can fall back to
//! a cheaper representation without affecting the decoder's next state.
use super::{
    extended::{Mode, other},
    lzhuf::{Bits, Model},
    *,
};
use unarc_rs::{
    amiga::AmigaEntryKind,
    dms::{DmsArchive, DmsEntryKind},
};

const TRACKS: usize = 80;
const ESC: u8 = 0x90;

fn crc(bytes: &[u8]) -> u16 {
    crc16::State::<crc16::ARC>::calculate(bytes)
}

fn rle(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        let b = data[i];
        let start = i;
        i += 1;
        while i < data.len() && data[i] == b {
            i += 1;
        }
        let n = i - start;
        if n >= 255 {
            out.extend([ESC, 255, b]);
            out.extend((n as u16).to_be_bytes());
        } else if n >= 4 || (b == ESC && n >= 2) {
            out.extend([ESC, n as u8, b]);
        } else if b == ESC {
            out.extend([ESC, 0]);
        } else {
            out.extend_from_slice(&data[start..i]);
        }
    }
    out
}

// The 14-bit MEDIUM and DEEP distances have an LH1-style prefix and
// eight literal low bits. QUICK uses a fixed 256-byte lookback.
fn lz(src: &[u8], method: u8, p: &Progress) -> Result<Vec<u8>> {
    let (min, max, window) = match method {
        2 => (2, 5, 256),
        3 => (3, 66, 16384),
        4 => (3, 60, 16384),
        _ => return Err(Error::Unsupported),
    };
    let mut head = vec![u16::MAX; 65536];
    let mut prev = vec![u16::MAX; src.len()];
    for (i, bytes) in src.windows(2).enumerate() {
        let key = u16::from_le_bytes([bytes[0], bytes[1]]) as usize;
        prev[i] = std::mem::replace(&mut head[key], i as u16);
    }
    let mut bits = Bits::default();
    let mut model = (method == 4).then(Model::new);
    let mut i = 0;
    let mut check = 0;
    while i < src.len() {
        if i >= check {
            p.check()?;
            check = i + 2048;
        }
        let limit = max.min(src.len() - i);
        let (mut len, mut offset) = (0, 0);
        let mut pos = prev[i] as usize;
        for _ in 0..64 {
            if pos >= i || i - pos > window || len == limit {
                break;
            }
            let mut n = 2;
            while n < limit && src[pos + n] == src[i + n] {
                n += 1;
            }
            if n > len {
                len = n;
                offset = i - pos - 1;
            }
            pos = prev[pos] as usize;
        }
        if len < min {
            let value = src[i] as usize;
            if let Some(m) = &mut model {
                m.write(value, &mut bits);
            } else {
                bits.put(256 + value, 9);
            }
            i += 1;
        } else {
            if method == 2 {
                bits.put(((len - 2) << 8) | offset, 11);
            } else {
                if let Some(m) = &mut model {
                    m.write(len + 253, &mut bits);
                } else {
                    bits.put(0, 1);
                    bits.prefix(len - 3);
                }
                bits.prefix(offset >> 8);
                bits.put(offset & 255, 8);
            }
            i += len;
        }
    }
    Ok(bits.data)
}

fn encode(raw: &[u8], level: i64, p: &Progress) -> Result<(u8, usize, Vec<u8>)> {
    if level == 0 {
        return Ok((0, raw.len(), raw.to_vec()));
    }
    let runs = rle(raw);
    // xDMS uses a 32,000 byte scratch buffer for both decoding stages.
    if runs.len() > 32000 {
        return Ok((0, raw.len(), raw.to_vec()));
    }
    let mut best = if runs.len() < raw.len() {
        (1, runs.len(), runs.clone())
    } else {
        (0, raw.len(), raw.to_vec())
    };
    let highest = match level {
        1..=3 => 1,
        4..=5 => 2,
        6..=7 => 3,
        _ => 4,
    };
    for method in 2..=highest {
        if best.2.len() <= 5 {
            break;
        }
        let packed = lz(&runs, method, p)?;
        if packed.len() < best.2.len() {
            best = (method, runs.len(), packed);
        }
    }
    Ok(best)
}

pub(super) fn write(out: &mut File, image: &[u8], level: i64, p: &Progress) -> Result<()> {
    let mut bytes = vec![0; 56];
    let mut total = 0usize;
    let mut highest = 0;
    let track_size = image.len() / TRACKS;
    for (number, raw) in image.chunks_exact(track_size).enumerate() {
        p.check()?;
        let (method, stage, packed) = encode(raw, level, p)?;
        total += packed.len();
        highest = highest.max(method);
        let mut track = [0u8; 20];
        track[..2].copy_from_slice(b"TR");
        track[3] = number as u8;
        track[6..8].copy_from_slice(&(packed.len() as u16).to_be_bytes());
        track[8..10].copy_from_slice(&(stage as u16).to_be_bytes());
        track[10..12].copy_from_slice(&(raw.len() as u16).to_be_bytes());
        track[13] = method;
        let sum = raw.iter().fold(0u16, |s, &b| s.wrapping_add(b as u16));
        track[14..16].copy_from_slice(&sum.to_be_bytes());
        track[16..18].copy_from_slice(&crc(&packed).to_be_bytes());
        let hcrc = crc(&track[..18]);
        track[18..20].copy_from_slice(&hcrc.to_be_bytes());
        bytes.extend(track);
        bytes.extend(packed);
    }
    bytes[..4].copy_from_slice(b"DMS!");
    if image.len() == 1802240 {
        bytes[11] = 16;
    }
    bytes[19] = 79;
    bytes[20..24].copy_from_slice(&(total as u32).to_be_bytes());
    bytes[24..28].copy_from_slice(&(image.len() as u32).to_be_bytes());
    bytes[51] = 1; // OFS
    bytes[53] = highest;
    let hcrc = crc(&bytes[4..54]);
    bytes[54..56].copy_from_slice(&hcrc.to_be_bytes());
    out.write_all(&bytes)?;
    Ok(())
}

pub(super) fn visit(
    file: File,
    path: &Path,
    password: &str,
    p: &Progress,
    mode: &mut Mode<'_>,
) -> Result<()> {
    p.check()?;
    if file.metadata()?.len() > dos::LIMIT {
        return Err(Error::Limit);
    }
    let mut ar =
        DmsArchive::open(file, (!password.is_empty()).then_some(password)).map_err(other)?;
    ar.set_image_stem(&stem(path));
    while let Some(item) = ar.get_next_entry().map_err(other)? {
        p.check()?;
        let dir = match item.kind {
            DmsEntryKind::Amiga(AmigaEntryKind::Directory) => true,
            DmsEntryKind::Amiga(AmigaEntryKind::HardLink | AmigaEntryKind::SymbolicLink) => {
                return Err(Error::Unsafe(item.name));
            }
            _ => false,
        };
        let e = Entry {
            name: portable(if dir {
                item.name.strip_suffix('/').unwrap_or(&item.name)
            } else {
                &item.name
            })?,
            size: item.size,
            dir,
            packed: (!matches!(item.kind, DmsEntryKind::Amiga(_))).then_some(item.packed_size),
            encrypted: item.encrypted,
        };
        // A damaged disk can appear as a raw-image entry. Force any deferred
        // track errors to surface even during inspection. Leave locked items
        // listable so the caller can ask for a password.
        let deferred = item.kind == DmsEntryKind::DiskImage
            && ar.image().is_empty()
            && (!e.encrypted || !password.is_empty());
        if !dir && (deferred || mode.wants(&e.name)?) {
            let data = ar.read(&item).map_err(other)?;
            mode.entry(e, &mut data.as_slice())?;
        } else {
            mode.entry(e, &mut io::empty())?;
        }
    }
    Ok(())
}
