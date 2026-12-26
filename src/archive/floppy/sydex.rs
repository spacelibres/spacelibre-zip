//! Sydex disk containers. Only complete 512-byte sectors are exposed to FAT.
use super::*;
mod lzhuf;

fn word(data: &[u8]) -> usize {
    u16::from_le_bytes([data[0], data[1]]) as usize
}

fn geometry(raw: &[u8], heads: usize, spt: usize) -> Result<()> {
    if raw.len() < SECTOR || word(&raw[24..]) != spt || word(&raw[26..]) != heads {
        return Err(Error::Changed);
    }
    Ok(())
}

// CopyQM indexes only the low six bits in the reflected CRC table.
fn cqm_crc(raw: &[u8]) -> u32 {
    let table: [u32; 64] = std::array::from_fn(|i| {
        let mut x = i as u32;
        for _ in 0..8 {
            x = if x & 1 == 1 {
                (x >> 1) ^ 0xedb88320
            } else {
                x >> 1
            };
        }
        x
    });
    raw.iter().fold(0, |crc, b| {
        (crc >> 8) ^ table[((crc as u8 ^ b) & 63) as usize]
    })
}
fn sum(bytes: &[u8]) -> u8 {
    bytes.iter().copied().fold(0, u8::wrapping_add)
}

pub(super) fn write_cqm(out: &mut File, raw: &[u8], p: &Progress) -> Result<()> {
    let mut h = [0u8; 133];
    h[..3].copy_from_slice(b"CQ\x14");
    h[3..28].copy_from_slice(&raw[11..36]);
    h[28..45].copy_from_slice(b"720K Double-Sided");
    h[90..92].copy_from_slice(&[80, 80]);
    h[92..96].copy_from_slice(&cqm_crc(raw).to_le_bytes());
    h[96..107].copy_from_slice(b"** NONE ** ");
    h[118] = 3;
    h[132] = sum(&h).wrapping_neg();
    let mut dst = io::BufWriter::new(out);
    dst.write_all(&h)?;
    // End each group on a track boundary. Even a full literal track fits i16.
    for track in raw.as_chunks::<4608>().0 {
        p.check()?;
        let mut literal = 0;
        let mut pos = 0;
        for run in track.chunk_by(|a, b| a == b) {
            if run.len() >= 5 {
                if literal < pos {
                    dst.write_all(&((pos - literal) as i16).to_le_bytes())?;
                    dst.write_all(&track[literal..pos])?;
                }
                dst.write_all(&(-(run.len() as i16)).to_le_bytes())?;
                dst.write_all(&run[..1])?;
                literal = pos + run.len();
            }
            pos += run.len();
        }
        if literal < pos {
            dst.write_all(&((pos - literal) as i16).to_le_bytes())?;
            dst.write_all(&track[literal..])?;
        }
    }
    dst.flush()?;
    Ok(())
}

fn cqm(mut src: &[u8], p: &Progress) -> Result<(Vec<u8>, usize, usize)> {
    let h = take(&mut src, 133)?;
    if &h[..3] != b"CQ\x14" || sum(h) != 0 {
        return Err(Error::Changed);
    }
    let (heads, spt, tracks) = (word(&h[18..]), word(&h[16..]), h[91] as usize);
    if word(&h[3..]) != SECTOR
        || !(1..=2).contains(&heads)
        || !(1..=MAX_SPT).contains(&spt)
        || !(1..=MAX_TRACKS).contains(&tracks)
        || h[90] != h[91]
        || h[88] > 1
        || h[113] != 0
    {
        return Err(Error::Unsupported);
    }
    take(&mut src, word(&h[111..]))?;
    let total = heads * spt * tracks * SECTOR;
    let mut raw = Vec::with_capacity(total);
    while raw.len() < total {
        p.check()?;
        let n = i16::from_le_bytes(take(&mut src, 2)?.try_into().unwrap());
        let count = n.unsigned_abs() as usize;
        if count == 0 || count > total - raw.len() {
            return Err(Error::Changed);
        }
        if n < 0 {
            raw.resize(raw.len() + count, take(&mut src, 1)?[0]);
        } else {
            raw.extend_from_slice(take(&mut src, count)?);
        }
    }
    if !src.is_empty() || cqm_crc(&raw).to_le_bytes() != h[92..96] {
        return Err(Error::Changed);
    }
    Ok((raw, heads, spt))
}

fn td_crc(data: &[u8]) -> u16 {
    let mut crc = 0u16;
    for b in data {
        crc ^= u16::from(*b) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0xa097
            } else {
                crc << 1
            };
        }
    }
    crc
}

// Method 2 repeats pairs, interspersed with runs of up to 255 literals.
fn mixed(sector: &[u8]) -> Vec<u8> {
    let mut buf = vec![2];
    let mut start = 0;
    let mut i = 0;
    let literals = |buf: &mut Vec<u8>, data: &[u8]| {
        for chunk in data.chunks(255) {
            buf.extend([0, chunk.len() as u8]);
            buf.extend_from_slice(chunk);
        }
    };
    while i + 8 <= sector.len() {
        let mut n = 2;
        while i + n < sector.len() && n < 510 && sector[i + n] == sector[i + n - 2] {
            n += 1;
        }
        if n < 8 {
            i += 1;
            continue;
        }
        literals(&mut buf, &sector[start..i]);
        buf.extend([1, (n / 2) as u8, sector[i], sector[i + 1]]);
        i += n & !1;
        start = i;
    }
    literals(&mut buf, &sector[start..]);
    buf
}

pub(super) fn write_td0(out: &mut File, raw: &[u8], level: i64, p: &Progress) -> Result<()> {
    let mut h = [b'T', b'D', 0, 0, 21, 0, 3, 0, 0, 2];
    if level >= 9 {
        h[..2].copy_from_slice(b"td");
    }
    out.write_all(&h)?;
    out.write_all(&td_crc(&h).to_le_bytes())?;
    let mut dst = Vec::new();
    for (i, track) in raw.as_chunks::<4608>().0.iter().enumerate() {
        p.check()?;
        let t = [9, (i / 2) as u8, (i % 2) as u8];
        dst.write_all(&t)?;
        dst.write_all(&[td_crc(&t) as u8])?;
        for (s, sector) in track.as_chunks::<SECTOR>().0.iter().enumerate() {
            dst.write_all(&[t[1], t[2], (s + 1) as u8, 2, 0, td_crc(sector) as u8])?;
            if level > 0
                && sector
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .all(|pair| pair == &sector[..2])
            {
                dst.write_all(&[5, 0, 1, 0, 1, sector[0], sector[1]])?;
            } else if let Some(encoded) = (level >= 6)
                .then(|| mixed(sector))
                .filter(|e| e.len() <= SECTOR)
            {
                dst.write_all(&(encoded.len() as u16).to_le_bytes())?;
                dst.write_all(&encoded)?;
            } else {
                dst.write_all(&[1, 2, 0])?;
                dst.write_all(sector)?;
            }
        }
    }
    dst.write_all(&[255, 255, 255, td_crc(&[255; 3]) as u8])?;
    if level >= 9 {
        out.write_all(&lzhuf::encode(&dst, p)?)?;
    } else {
        out.write_all(&dst)?;
    }
    Ok(())
}

fn sector(mut src: &[u8], mut dest: &mut [u8]) -> Result<()> {
    let method = take(&mut src, 1)?[0];
    if method == 0 {
        dest.copy_from_slice(take(&mut src, SECTOR)?);
    } else {
        while !dest.is_empty() {
            let pair = take(&mut src, 2)?;
            let (count, len) = match (method, pair[0]) {
                (1, _) => (word(pair), 2),
                (2, 0) => (1, pair[1] as usize),
                (2, n @ 1..=2) => (pair[1] as usize, 1usize << n),
                _ => return Err(Error::Unsupported),
            };
            if count == 0 || len == 0 || count * len > dest.len() {
                return Err(Error::Changed);
            }
            let pattern = take(&mut src, len)?;
            let (run, rest) = dest.split_at_mut(count * len);
            for chunk in run.chunks_exact_mut(len) {
                chunk.copy_from_slice(pattern);
            }
            dest = rest;
        }
    }
    if !src.is_empty() {
        return Err(Error::Changed);
    }
    Ok(())
}

fn td0(mut src: &[u8], p: &Progress) -> Result<(Vec<u8>, usize, usize)> {
    let h = take(&mut src, 12)?;
    let heads = h[9] as usize;
    let packed = match &h[..2] {
        b"TD" => false,
        b"td" if (20..30).contains(&h[4]) => true,
        _ => return Err(Error::Unsupported),
    };
    if h[2] != 0 || !(1..=2).contains(&heads) {
        return Err(Error::Unsupported);
    }
    if td_crc(&h[..10]).to_le_bytes() != h[10..] {
        return Err(Error::Changed);
    }
    let mut body = lzhuf::Body::new(src, packed);
    if h[7] & 128 != 0 {
        let crc = word(body.take(2)?);
        let mut comment = body.take(8)?.to_vec();
        let len = word(&comment);
        comment.extend_from_slice(body.take(len)?);
        if td_crc(&comment) as usize != crc {
            return Err(Error::Changed);
        }
    }
    let mut raw = Vec::new();
    let mut spt = 0;
    let mut track = 0;
    loop {
        p.check()?;
        let t: [u8; 4] = body.take(4)?.try_into().unwrap();
        if t[0] == 255 {
            break;
        }
        let size = t[0] as usize;
        if td_crc(&t[..3]) as u8 != t[3]
            || track >= MAX_TRACKS * heads
            || t[1] as usize != track / heads
            || t[2] as usize != track % heads
            || !(1..=MAX_SPT).contains(&size)
            || (track > 0 && size != spt)
        {
            return Err(Error::Changed);
        }
        spt = size;
        let start = raw.len();
        raw.resize(start + spt * SECTOR, 0);
        let mut seen = [false; MAX_SPT];
        for _ in 0..spt {
            let d: [u8; 6] = body.take(6)?.try_into().unwrap();
            let id = d[2] as usize;
            if d[..2] != t[1..3]
                || d[3] != 2
                || d[4] != 0
                || !(1..=spt).contains(&id)
                || seen[id - 1]
            {
                return Err(Error::Changed);
            }
            seen[id - 1] = true;
            let pos = start + (id - 1) * SECTOR;
            let dst = &mut raw[pos..pos + SECTOR];
            let len = word(body.take(2)?);
            sector(body.take(len)?, dst)?;
            if td_crc(dst) as u8 != d[5] {
                return Err(Error::Changed);
            }
        }
        track += 1;
    }
    if !body.finished() || track == 0 || !track.is_multiple_of(heads) {
        return Err(Error::Changed);
    }
    Ok((raw, heads, spt))
}

pub(super) fn decode(src: &[u8], kind: Kind, p: &Progress) -> Result<Vec<u8>> {
    let (raw, heads, spt) = if kind == Kind::Td0 {
        td0(src, p)?
    } else {
        cqm(src, p)?
    };
    geometry(&raw, heads, spt)?;
    Ok(raw)
}

#[test]
fn reject_partial_or_malformed_runs() {
    let mut out = [0; SECTOR];
    sector(&[2, 1, 255, 45, 99, 0, 2, 1, 2], &mut out).unwrap();
    assert_eq!(&out[508..], &[45, 99, 1, 2]);
    for invalid in [
        &[0][..],
        &[1, 0, 0, 1, 1],
        &[1, 1, 1, 1, 1],
        &[1, 0, 1, 0, 0, 0],
        &[2, 1, 0, 1, 1],
        &[2, 0, 0],
        &[2, 255, 255],
        &[3],
    ] {
        assert!(sector(invalid, &mut out).is_err());
    }
    let mut disk = vec![0u8; 133];
    disk[..5].copy_from_slice(b"CQ\x14\0\x02");
    disk[16] = 1;
    disk[18] = 1;
    disk[90..92].fill(1);
    disk[132] = sum(&disk).wrapping_neg();
    disk.extend([0, 254, 0]);
    let p = Progress::default();
    assert!(cqm(&disk, &p).is_ok());
    for n in [0i16, -513, i16::MIN, 512] {
        disk[133..135].copy_from_slice(&n.to_le_bytes());
        assert!(cqm(&disk, &p).is_err());
    }
}

#[test]
#[ignore = "requires decompressed libdsk 1.5.9 fixtures in DSK_FIXTURES"]
fn libdsk_reference() {
    use sha2::{Digest, Sha256};
    let root = PathBuf::from(std::env::var_os("DSK_FIXTURES").unwrap());
    let p = Progress::default();
    let a = td0(&fs::read(root.join("plain.td0")).unwrap(), &p).unwrap();
    let compressed = fs::read(root.join("packed.td0")).unwrap();
    let advanced = td0(&compressed, &p).unwrap();
    assert!(advanced == a);
    assert!(td0(&compressed[..compressed.len() - 1], &p).is_err());
    let b = cqm(&fs::read(root.join("disk.cqm")).unwrap(), &p).unwrap();
    assert!(a == b);
    assert_eq!((a.0.len(), a.1, a.2), (737280, 2, 9));
    let digest = Sha256::digest(&a.0)
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect::<String>();
    assert_eq!(
        digest,
        "2e484372a7888173e48526e15262fb03e74c11f197c01d2816d41696726fe3bd"
    );
}
