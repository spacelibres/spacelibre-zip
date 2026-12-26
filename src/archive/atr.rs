//! Atari DOS data disks. The first three sectors use 128 bytes even on 2.0D.
use super::{extended::Mode, *};
use std::io::{Cursor, Seek};
use unarc_rs::atr::{AtrArchive, AtrFilesystem};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AtrLayout {
    /// Smallest image that fits after rounding each file separately.
    #[default]
    Auto,
    Dos20s,
    Dos25,
    Dos20d,
}

#[derive(Clone, Copy)]
struct Disk {
    layout: AtrLayout,
    width: usize,
    sectors: usize,
}

const DISKS: [Disk; 3] = [
    Disk {
        layout: AtrLayout::Dos20s,
        width: 128,
        sectors: 720,
    },
    Disk {
        layout: AtrLayout::Dos25,
        width: 128,
        sectors: 1040,
    },
    Disk {
        layout: AtrLayout::Dos20d,
        width: 256,
        sectors: 720,
    },
];

impl Disk {
    fn len(self) -> usize {
        16 + 3 * 128 + (self.sectors - 3) * self.width
    }
    fn pos(self, s: usize) -> usize {
        16 + 3 * 128 + (s - 4) * self.width
    }
    fn slot(self, i: usize) -> usize {
        self.pos(361 + i / 8) + 16 * (i % 8)
    }
    fn blocks(self, size: u64) -> u64 {
        size.div_ceil((self.width - 3) as u64).max(1)
    }
    fn available(self) -> impl Iterator<Item = usize> {
        // Sector 720 is inaccessible. Enhanced density DOS 2.5 uses
        // 10-bit links and stores its second allocation map at 1024.
        (4..=self.sectors.min(1023)).filter(|s| !matches!(*s, 360..=368 | 720))
    }
}

fn encode_name(e: &Entry) -> Result<[u8; 11]> {
    if e.dir || e.name.contains('/') {
        return Err(Error::FlatOnly);
    }
    let (base, ext) = e.name.split_once('.').unwrap_or((&e.name, ""));
    if !(1..=8).contains(&base.len())
        || ext.len() > 3
        || !base
            .bytes()
            .chain(ext.bytes())
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err(Error::AtrName(e.name.clone()));
    }
    let mut name = [b' '; 11];
    name[..base.len()].copy_from_slice(base.as_bytes());
    name[8..8 + ext.len()].copy_from_slice(ext.as_bytes());
    Ok(name)
}

pub(super) fn write(
    out: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    layout: AtrLayout,
    p: &Progress,
) -> Result<()> {
    if entries.len() > 64 {
        return Err(Error::Limit);
    }
    let names = entries
        .iter()
        .map(encode_name)
        .collect::<Result<Vec<_>>>()?;
    let d = DISKS
        .into_iter()
        .find(|d| {
            (layout == AtrLayout::Auto || layout == d.layout)
                && entries.iter().map(|e| d.blocks(e.size)).sum::<u64>()
                    <= d.available().count() as u64
        })
        .ok_or(Error::Limit)?;
    let mut img = vec![0; d.len()];
    img[..2].copy_from_slice(&[0x96, 2]);
    img[2..4].copy_from_slice(&((d.len() / 16 - 1) as u16).to_le_bytes());
    img[4..6].copy_from_slice(&(d.width as u16).to_le_bytes());
    let capacity = d.width - 3;
    let available: Vec<_> = d.available().collect();
    let mut used = 0;
    for (i, ((e, path), name)) in entries.iter().zip(paths).zip(names).enumerate() {
        p.check()?;
        let count = d.blocks(e.size) as usize;
        let blocks = &available[used..used + count];
        used += count;
        let loc = d.slot(i);
        let rec = &mut img[loc..loc + 16];
        rec[0] = if blocks[count - 1] > 719 { 3 } else { 0x42 };
        rec[1..3].copy_from_slice(&(count as u16).to_le_bytes());
        rec[3..5].copy_from_slice(&(blocks[0] as u16).to_le_bytes());
        rec[5..].copy_from_slice(&name);
        let mut input = pack::input(path, e, p)?;
        for (j, &s) in blocks.iter().enumerate() {
            let block = &mut img[d.pos(s)..d.pos(s) + d.width];
            let next = blocks.get(j + 1).copied().unwrap_or(0);
            let len = (e.size as usize - j * capacity).min(capacity);
            input.read_exact(&mut block[..len])?;
            block[capacity..].copy_from_slice(&[
                ((i << 2) | (next >> 8)) as u8,
                next as u8,
                len as u8,
            ]);
        }
        if input.read(&mut [0])? != 0 {
            return Err(Error::Changed);
        }
    }
    let mut map = [0u8; 128];
    let mut free = [0u16; 2];
    for &s in &available[used..] {
        map[s / 8] |= 128 >> (s % 8);
        free[usize::from(s >= 720)] += 1;
    }
    let v = d.pos(360);
    img[v] = 2;
    img[v + 1..v + 3].copy_from_slice(&(available.len() as u16).to_le_bytes());
    img[v + 3..v + 5].copy_from_slice(&free[0].to_le_bytes());
    img[v + 10..v + 100].copy_from_slice(&map[..90]);
    if d.layout == AtrLayout::Dos25 {
        // The second VTOC repeats the bitmap starting at sector 48.
        let v = d.pos(1024);
        img[v..v + 122].copy_from_slice(&map[6..]);
        img[v + 122..v + 124].copy_from_slice(&free[1].to_le_bytes());
    }
    out.write_all(&img)?;
    Ok(())
}

fn word(bytes: &[u8], at: usize) -> usize {
    u16::from_le_bytes([bytes[at], bytes[at + 1]]) as usize
}

// Only allocated data sectors can be claimed, once each across the whole directory.
fn allocated(d: Disk, img: &[u8]) -> Result<[bool; 1024]> {
    let v = d.pos(360);
    if img[v] != 2 || word(img, v + 1) != d.available().count() {
        return Err(Error::Changed);
    }
    let mut map = [0u8; 128];
    map[..90].copy_from_slice(&img[v + 10..v + 100]);
    let mut expected = [word(img, v + 3), 0];
    if d.layout == AtrLayout::Dos25 {
        let second = d.pos(1024);
        if img[second..second + 84] != map[6..90] {
            return Err(Error::Changed);
        }
        map[90..].copy_from_slice(&img[second + 84..second + 122]);
        expected[1] = word(img, second + 122);
    }
    let mut free = [0usize; 2];
    let mut owned = [false; 1024];
    for s in d.available() {
        if map[s / 8] & (128 >> (s % 8)) == 0 {
            owned[s] = true
        } else {
            free[usize::from(s >= 720)] += 1
        }
    }
    if expected != free
        || free.iter().sum::<usize>() != map.iter().map(|b| b.count_ones() as usize).sum::<usize>()
    {
        return Err(Error::Changed);
    }
    Ok(owned)
}

pub(super) fn visit(mut file: File, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    let mut header = [0; 16];
    file.read_exact(&mut header)?;
    file.rewind()?;
    let len = file.metadata()?.len();
    let declared = 16 + 16 * (word(&header, 2) + (usize::from(header[6]) << 16));
    let mut legacy = |f| extended::legacy(f, Path::new("disk.atr"), "", p, mode);
    let Some(d) = DISKS.into_iter().find(|d| d.len() as u64 == len) else {
        if DISKS.iter().any(|d| d.len() == declared) {
            return Err(Error::Changed);
        }
        return legacy(file);
    };
    if header[..2] != [0x96, 2] || word(&header, 4) != d.width || declared != d.len() {
        return Err(Error::Changed);
    }
    let mut img = vec![0; d.len()];
    file.read_exact(&mut img)?;
    let mut reader = AtrArchive::new(Cursor::new(&img)).ok();
    if reader
        .as_ref()
        .is_some_and(|ar| ar.filesystem() != AtrFilesystem::AtariDos2)
    {
        file.rewind()?;
        return legacy(file);
    }
    let mut owned = allocated(d, &img)?;
    for i in 0..64 {
        p.check()?;
        let rec = &img[d.slot(i)..d.slot(i) + 16];
        let flag = rec[0] & !0x20; // Ignore write protection.
        if rec[0] == 0 {
            break;
        }
        if flag & 0x80 != 0 {
            continue;
        }
        if !matches!(flag, 0x42 | 0x43 | 0x03 | 0x40) {
            return Err(Error::Changed);
        }
        if rec[5..].iter().any(|b| matches!(b & 127, b'/' | b'\\')) {
            return Err(Error::Unsafe("ATR".into()));
        }
        let mut s = word(rec, 3);
        let mut high = false;
        let mut data = Vec::new();
        for _ in 0..word(rec, 1) {
            if !std::mem::take(owned.get_mut(s).ok_or(Error::Changed)?) {
                return Err(Error::Changed);
            }
            high |= s >= 721;
            let block = &img[d.pos(s)..d.pos(s) + d.width];
            let (payload, trailer) = block.split_at(d.width - 3);
            if trailer[0] >> 2 != i as u8 && trailer != [0, 0, 0] {
                return Err(Error::Changed);
            }
            data.extend_from_slice(payload.get(..trailer[2] as usize).ok_or(Error::Changed)?);
            s = usize::from(trailer[0] & 3) * 256 + usize::from(trailer[1]);
        }
        if s != 0 || high != (flag == 3) {
            return Err(Error::Changed);
        }
        let name = if let Some(ar) = &mut reader {
            // Preserve ATASCII conversion for pre-existing disks.
            ar.get_next_entry()
                .map_err(extended::other)?
                .ok_or(Error::Changed)?
                .name
        } else {
            // Some readers require one nonempty file to recognize DOS 2.
            if !data.is_empty() {
                return Err(Error::Changed);
            }
            let base = std::str::from_utf8(&rec[5..13])
                .map_err(extended::other)?
                .trim_end();
            let ext = std::str::from_utf8(&rec[13..])
                .map_err(extended::other)?
                .trim_end();
            if ext.is_empty() {
                base.to_owned()
            } else {
                format!("{base}.{ext}")
            }
        };
        mode.entry(
            Entry {
                name: portable(&name)?,
                size: data.len() as u64,
                packed: None,
                dir: false,
                encrypted: false,
            },
            &mut data.as_slice(),
        )?;
    }
    Ok(())
}
