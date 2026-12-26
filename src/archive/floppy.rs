//! FAT12 floppies. Keep sector containers separate from the filesystem.
//! MSA: per-track big-endian RLE. IMD: ImageDisk manual, section 6.
use super::*;
mod edsk;
mod sydex;
use std::io::{Cursor, Seek};

const SECTOR: usize = 512;
const MAX_TRACKS: usize = 86;
const MAX_SPT: usize = 36;

pub(super) fn write(
    out: &mut File,
    fmt: Format,
    entries: &[Entry],
    paths: &[PathBuf],
    level: i64,
    p: &Progress,
) -> Result<()> {
    let kind = fmt.kind;
    let spt = fmt.floppy_sectors_per_track().ok_or(Error::Unsupported)?;
    let dd = spt == 9;
    let capacity = 80 * 2 * usize::from(spt) * SECTOR;
    if entries.iter().map(|e| e.size).sum::<u64>() > capacity as u64 {
        return Err(Error::Limit);
    }
    let mut disk = Cursor::new(vec![0; capacity]);
    let options = fatfs::FormatVolumeOptions::new()
        .fat_type(fatfs::FatType::Fat12)
        .bytes_per_cluster(if dd { 1024 } else { 512 })
        .max_root_dir_entries(if dd { 112 } else { 224 })
        .sectors_per_track(spt)
        .heads(2)
        .media(if dd { 0xf9 } else { 0xf0 });
    fatfs::format_volume(&mut disk, options)?;
    disk.rewind()?;
    let fs = fatfs::FileSystem::new(&mut disk, fatfs::FsOptions::new())?;
    {
        let root = fs.root_dir();
        for (e, path) in entries.iter().zip(paths) {
            p.check()?;
            // create_* can silently reuse a short alias of an earlier long name.
            if root.open_file(&e.name).is_ok() || root.open_dir(&e.name).is_ok() {
                return Err(Error::Duplicate(e.name.clone()));
            }
            if e.dir {
                root.create_dir(&e.name)?;
            } else {
                let mut f = root.create_file(&e.name)?;
                io::copy(&mut pack::input(path, e, p)?, &mut f)?;
                f.flush()?;
            }
        }
    }
    fs.unmount()?;
    let raw = disk.into_inner();
    match kind {
        Kind::Fat => out.write_all(&raw)?,
        Kind::D88 => write_d88(out, &raw, spt, p)?,
        Kind::Td0 => sydex::write_td0(out, &raw, level, p)?,
        Kind::Cqm => sydex::write_cqm(out, &raw, p)?,
        Kind::Edsk => edsk::write(out, &raw, fmt.suffix == "edsk", p)?,
        Kind::Msa => {
            for n in [0x0e0f, spt, 1, 0, 79] {
                out.write_all(&n.to_be_bytes())?;
            }
            for track in raw.chunks_exact(SECTOR * spt as usize) {
                p.check()?;
                let mut buf = Vec::with_capacity(track.len());
                for run in track.chunk_by(|a, b| a == b) {
                    if run.len() >= 4 || run[0] == 0xe5 {
                        buf.extend([0xe5, run[0]]);
                        buf.extend((run.len() as u16).to_be_bytes());
                    } else {
                        buf.extend_from_slice(run);
                    }
                }
                let bytes = if buf.len() < track.len() {
                    &buf[..]
                } else {
                    track
                };
                out.write_all(&(bytes.len() as u16).to_be_bytes())?;
                out.write_all(bytes)?;
            }
        }
        Kind::Imd => {
            let t = time::OffsetDateTime::now_utc();
            write!(
                out,
                "IMD 1.18: {:02}/{:02}/{} {:02}:{:02}:{:02}\r\nSpaceLibre ZIP FAT12\r\n\x1a",
                t.day(),
                t.month() as u8,
                t.year(),
                t.hour(),
                t.minute(),
                t.second()
            )?;
            for (i, track) in raw.chunks_exact(SECTOR * spt as usize).enumerate() {
                p.check()?;
                out.write_all(&[3, (i / 2) as u8, (i % 2) as u8, spt as u8, 2])?;
                for n in 1..=spt as u8 {
                    out.write_all(&[n])?;
                }
                for sector in track.as_chunks::<SECTOR>().0 {
                    if sector.iter().all(|&b| b == sector[0]) {
                        out.write_all(&[2, sector[0]])?;
                    } else {
                        out.write_all(&[1])?;
                        out.write_all(sector)?;
                    }
                }
            }
        }
        _ => return Err(Error::Unsupported),
    }
    Ok(())
}

fn take<'a>(data: &mut &'a [u8], len: usize) -> Result<&'a [u8]> {
    data.split_off(..len).ok_or(Error::Changed)
}

// D88 stores one 16-byte descriptor per physical sector. We write one
// 2DD disk with 164 offset slots, 80 cylinders and two sides.
fn write_d88(out: &mut File, raw: &[u8], spt: u16, p: &Progress) -> Result<()> {
    let mut header = [0u8; 688];
    header[27] = 0x10;
    let stride = (16 + SECTOR) * usize::from(spt);
    header[28..32].copy_from_slice(&((688 + 160 * stride) as u32).to_le_bytes());
    for (i, slot) in header[32..672]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        slot.copy_from_slice(&((688 + i * stride) as u32).to_le_bytes());
    }
    out.write_all(&header)?;
    let mut desc = [0u8; 16];
    desc[3] = 2;
    desc[4..6].copy_from_slice(&spt.to_le_bytes());
    desc[14..].copy_from_slice(&(SECTOR as u16).to_le_bytes());
    let mut dst = io::BufWriter::new(out);
    for (i, track) in raw.chunks_exact(usize::from(spt) * SECTOR).enumerate() {
        p.check()?;
        desc[0] = (i / 2) as u8;
        desc[1] = (i % 2) as u8;
        for (s, sector) in track.as_chunks::<SECTOR>().0.iter().enumerate() {
            desc[2] = (s + 1) as u8;
            dst.write_all(&desc)?;
            dst.write_all(sector)?;
        }
    }
    dst.flush()?;
    Ok(())
}

fn d88(data: &[u8], p: &Progress) -> Result<Vec<u8>> {
    if data.len() < 672 || !matches!(data[27], 0 | 0x10 | 0x20) {
        return Err(Error::Unsupported);
    }
    let dword = |pos: usize| u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
    let start = dword(32);
    if dword(28) != data.len() || !matches!(start, 672 | 688) || start >= data.len() {
        return Err(Error::Changed);
    }
    let mut src = &data[start..];
    let mut raw = Vec::new();
    let mut spt = 0;
    let mut ended = false;
    let mut tracks = 0;
    for (i, pos) in (32..start).step_by(4).enumerate() {
        p.check()?;
        let offset = dword(pos);
        if offset == 0 {
            ended = true;
            continue;
        }
        if ended || offset != data.len() - src.len() || src.len() < 16 {
            return Err(Error::Changed);
        }
        let count = u16::from_le_bytes([src[4], src[5]]) as usize;
        if !(1..=MAX_SPT).contains(&count) || (i > 0 && count != spt) {
            return Err(Error::Unsupported);
        }
        spt = count;
        let base = raw.len();
        raw.resize(base + spt * SECTOR, 0);
        let mut seen = [false; MAX_SPT];
        for _ in 0..spt {
            let h = take(&mut src, 16)?;
            let id = h[2] as usize;
            if h[0] as usize != i / 2
                || h[1] as usize != i % 2
                || h[3] != 2
                || h[4..6] != (spt as u16).to_le_bytes()
                || h[6..9] != [0, 0, 0]
                || h[14..16] != (SECTOR as u16).to_le_bytes()
                || !(1..=spt).contains(&id)
                || seen[id - 1]
            {
                return Err(Error::Changed);
            }
            seen[id - 1] = true;
            let off = base + (id - 1) * SECTOR;
            raw[off..off + SECTOR].copy_from_slice(take(&mut src, SECTOR)?);
        }
        tracks += 1;
    }
    if !src.is_empty()
        || tracks == 0
        || tracks % 2 != 0
        || raw[24..26] != (spt as u16).to_le_bytes()
        || raw[26..28] != 2u16.to_le_bytes()
    {
        return Err(Error::Changed);
    }
    Ok(raw)
}

fn msa(mut src: &[u8], p: &Progress) -> Result<Vec<u8>> {
    fn word(src: &mut &[u8]) -> Result<usize> {
        Ok(u16::from_be_bytes(take(src, 2)?.try_into().unwrap()) as usize)
    }
    if word(&mut src)? != 0x0e0f {
        return Err(Error::Unsupported);
    }
    let spt = word(&mut src)?;
    let heads = word(&mut src)? + 1;
    let start = word(&mut src)?;
    let tracks = word(&mut src)? + 1;
    if start != 0 || heads > 2 || tracks > MAX_TRACKS || !(1..=MAX_SPT).contains(&spt) {
        return Err(Error::Unsupported);
    }
    let size = SECTOR * spt;
    let mut disk = Vec::with_capacity(size * heads * tracks);
    for _ in 0..heads * tracks {
        p.check()?;
        let n = word(&mut src)?;
        let mut track = take(&mut src, n)?;
        if n == size {
            disk.extend_from_slice(track);
            continue;
        }
        let end = disk.len() + size;
        while !track.is_empty() {
            let b = take(&mut track, 1)?[0];
            let (value, count) = if b == 0xe5 {
                (take(&mut track, 1)?[0], word(&mut track)?)
            } else {
                (b, 1)
            };
            if count == 0 || disk.len() + count > end {
                return Err(Error::Changed);
            }
            disk.resize(disk.len() + count, value);
        }
        if disk.len() != end {
            return Err(Error::Changed);
        }
    }
    if !src.is_empty() {
        return Err(Error::Changed);
    }
    Ok(disk)
}

#[test]
fn interleaved_sector_map() {
    let mut sample = b"IMD 1.18: 01/01/2000 00:00:00\r\n\x1a".to_vec();
    sample.extend([3, 0, 0, 3, 2, 1, 3, 2, 2, 10, 2, 30, 2, 20]);
    let p = Progress::default();
    let raw = imd(&sample, &p).unwrap();
    assert!(
        raw.as_chunks::<SECTOR>()
            .0
            .iter()
            .zip([10, 20, 30])
            .all(|(sector, b)| sector == &[b; SECTOR])
    );
    let last = sample.len() - 7;
    sample[last] = 3;
    assert!(imd(&sample, &p).is_err());
}

// Uniform 512-byte sectors with normal read status. Honour interleaved sector IDs.
fn imd(data: &[u8], p: &Progress) -> Result<Vec<u8>> {
    if !data.starts_with(b"IMD ") {
        return Err(Error::Unsupported);
    }
    let mut src = &data[data.iter().position(|&b| b == 26).ok_or(Error::Changed)? + 1..];
    let mut tracks = std::collections::BTreeMap::new();
    let mut spt = 0;
    let mut heads = 1;
    let mut cylinders = 0;
    while !src.is_empty() {
        p.check()?;
        let h = take(&mut src, 5)?;
        let c = usize::from(h[1]);
        let side = usize::from(h[2]);
        let count = usize::from(h[3]);
        if h[0] > 5
            || c >= MAX_TRACKS
            || side > 1
            || !(1..=MAX_SPT).contains(&count)
            || h[4] != 2
            || (spt != 0 && spt != count)
        {
            return Err(Error::Unsupported);
        }
        spt = count;
        heads = heads.max(side + 1);
        cylinders = cylinders.max(c + 1);
        let map = take(&mut src, count)?;
        let mut seen = 0u64;
        let mut track = vec![0; SECTOR * count];
        for &id in map {
            let n = usize::from(id);
            if !(1..=count).contains(&n) || seen & (1 << n) != 0 {
                return Err(Error::Changed);
            }
            seen |= 1 << n;
            let sector = &mut track[(n - 1) * SECTOR..n * SECTOR];
            match take(&mut src, 1)?[0] {
                1 => sector.copy_from_slice(take(&mut src, SECTOR)?),
                2 => sector.fill(take(&mut src, 1)?[0]),
                _ => return Err(Error::Unsupported),
            }
        }
        if tracks.insert((c, side), track).is_some() {
            return Err(Error::Changed);
        }
    }
    if cylinders == 0 || tracks.len() != heads * cylinders {
        return Err(Error::Changed);
    }
    Ok(tracks.into_values().flatten().collect())
}

pub(super) fn decode(
    file: File,
    kind: Kind,
    p: &Progress,
    mode: &mut extended::Mode<'_>,
) -> Result<Option<File>> {
    if kind == Kind::Fat {
        return Ok(Some(file));
    }
    const MAX: u64 = 4 << 20;
    let mut src = vec![];
    file.take(MAX + 1).read_to_end(&mut src)?;
    if src.len() as u64 > MAX {
        return Err(Error::Limit);
    }
    let raw = match kind {
        Kind::Msa => msa(&src, p)?,
        Kind::Imd => imd(&src, p)?,
        Kind::D88 => d88(&src, p)?,
        Kind::Td0 | Kind::Cqm => sydex::decode(&src, kind, p)?,
        Kind::Edsk => match edsk::decode(&src, p, mode)? {
            Some(raw) => raw,
            None => return Ok(None),
        },
        _ => return Err(Error::Unsupported),
    };
    // A missing final track must not be mistaken for unused space.
    if raw.len() < SECTOR
        || u16::from_le_bytes([raw[11], raw[12]]) != 512
        || u16::from_le_bytes([raw[19], raw[20]]) as usize * SECTOR != raw.len()
    {
        return Err(Error::Changed);
    }
    let mut disk = tempfile::tempfile()?;
    disk.write_all(&raw)?;
    disk.rewind()?;
    Ok(Some(disk))
}
