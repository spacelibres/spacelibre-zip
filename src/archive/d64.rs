//! Commodore 1541 sector images. The 35-track writer reserves track 18
//! for the allocation map and directory. Files own whole 254-byte payloads.
use super::{extended::Mode, *};
use unarc_rs::cbm::{CbmFileType, entry_name};

const IMAGE: usize = 683 * 256;
const BAM: usize = 17 * 21 * 256;
const DIR: [u8; 18] = [
    1, 4, 7, 10, 13, 16, 2, 5, 8, 11, 14, 17, 3, 6, 9, 12, 15, 18,
];

fn sectors(track: u8) -> u8 {
    match track {
        1..=17 => 21,
        18..=24 => 19,
        25..=30 => 18,
        _ => 17,
    }
}
fn start(track: u8) -> usize {
    (1..track).map(|t| usize::from(sectors(t))).sum()
}
fn position(t: u8, s: u8) -> usize {
    (start(t) + usize::from(s)) * 256
}

fn name(e: &Entry) -> Result<(&str, u8)> {
    if e.dir || e.name.contains('/') {
        return Err(Error::FlatOnly);
    }
    let invalid = || Error::D64Name(e.name.clone());
    let (stem, ext) = e.name.rsplit_once('.').ok_or_else(invalid)?;
    if !cbm::valid_stem(stem) {
        return Err(invalid());
    }
    let kind = match ext {
        "seq" => 0x81,
        "prg" => 0x82,
        "usr" => 0x83,
        _ => return Err(invalid()),
    };
    Ok((stem, kind))
}

fn allocate(image: &mut [u8], track: u8, sector: u8) -> usize {
    let count = BAM + 4 * usize::from(track);
    image[count] -= 1;
    image[count + 1 + usize::from(sector / 8)] &= !(1 << (sector % 8));
    position(track, sector)
}

fn data_blocks() -> Vec<[u8; 2]> {
    let mut blocks = Vec::with_capacity(664);
    // Alternate sides of the directory track. Use ten-sector interleave,
    // advancing to a free sector when a track length shares a factor.
    for t in (1..=17).rev().zip(19..=35).flat_map(|(a, b)| [a, b]) {
        let n = sectors(t);
        let mut used = 0u32;
        let mut s = 0;
        for _ in 0..n {
            while used & (1 << s) != 0 {
                s = (s + 1) % n;
            }
            used |= 1 << s;
            blocks.push([t, s]);
            s = (s + 10) % n;
        }
    }
    blocks
}

pub(super) fn write(
    out: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    p: &Progress,
) -> Result<()> {
    if entries.len() > 144 {
        return Err(Error::Limit);
    }
    let mut image = vec![0u8; IMAGE];
    image[BAM..BAM + 3].copy_from_slice(&[18, 1, b'A']);
    for t in 1..=35 {
        let i = BAM + 4 * usize::from(t);
        let n = sectors(t);
        image[i] = n;
        image[i + 1..i + 4].copy_from_slice(&((1u32 << n) - 1).to_le_bytes()[..3]);
    }
    image[BAM + 0x90..BAM + 0xab].fill(0xa0);
    image[BAM + 0x90..BAM + 0x9e].copy_from_slice(b"SPACELIBRE ZIP");
    image[BAM + 0xa2..BAM + 0xa7].copy_from_slice(b"SL\xa02A");
    allocate(&mut image, 18, 0);
    let dirs = &DIR[..entries.len().div_ceil(8)];
    for (i, &sector) in dirs.iter().enumerate() {
        let at = allocate(&mut image, 18, sector);
        let link = dirs.get(i + 1).map_or([0, 255], |&s| [18, s]);
        image[at..at + 2].copy_from_slice(&link);
    }
    let blocks = data_blocks();
    let mut cursor = 0;
    let mut stems = HashSet::new();
    for (i, (e, path)) in entries.iter().zip(paths).enumerate() {
        p.check()?;
        let (stem, kind) = name(e)?;
        if !stems.insert(stem) {
            return Err(Error::Duplicate(stem.into()));
        }
        let count = e.size.div_ceil(254).max(1);
        if count > (blocks.len() - cursor) as u64 {
            return Err(Error::Limit);
        }
        let chain = &blocks[cursor..cursor + count as usize];
        cursor += chain.len();
        let entry = position(18, dirs[i / 8]) + 32 * (i % 8);
        image[entry + 2] = kind;
        image[entry + 3..entry + 5].copy_from_slice(&chain[0]);
        image[entry + 5..entry + 21].fill(0xa0);
        image[entry + 5..entry + 5 + stem.len()].copy_from_slice(stem.as_bytes());
        image[entry + 30..entry + 32].copy_from_slice(&(count as u16).to_le_bytes());
        let mut src = pack::input(path, e, p)?;
        let mut left = e.size as usize;
        for (j, &[t, s]) in chain.iter().enumerate() {
            let at = allocate(&mut image, t, s);
            let len = left.min(254);
            let link = chain.get(j + 1).copied().unwrap_or([0, len as u8 + 1]);
            image[at..at + 2].copy_from_slice(&link);
            src.read_exact(&mut image[at + 2..at + 2 + len])?;
            left -= len;
        }
        if src.read(&mut [0])? != 0 {
            return Err(Error::Changed);
        }
    }
    out.write_all(&image)?;
    Ok(())
}

struct Disk {
    bytes: Vec<u8>,
    tracks: u8,
    claimed: HashSet<usize>,
}
impl Disk {
    fn read(mut file: File) -> Result<Self> {
        let len = file.metadata()?.len();
        let tracks = [35, 40, 42]
            .into_iter()
            .find(|&t| {
                let sectors = start(t + 1) as u64;
                len == sectors * 256 || len == sectors * 257
            })
            .ok_or(Error::Changed)?;
        let mut bytes = vec![0; len as usize];
        file.read_exact(&mut bytes)?;
        if file.read(&mut [0])? != 0 {
            return Err(Error::Changed);
        }
        let n = start(tracks + 1);
        if bytes[n * 256..].iter().any(|&b| b != 1) {
            return Err(Error::Changed);
        }
        if bytes[BAM + 2] != b'A' && &bytes[BAM + 0xa5..BAM + 0xa7] != b"2A" {
            return Err(Error::Unsupported);
        }
        for t in 1..=35 {
            let pos = BAM + 4 * usize::from(t);
            let map = u32::from_le_bytes([bytes[pos + 1], bytes[pos + 2], bytes[pos + 3], 0]);
            if (map & ((1 << sectors(t)) - 1)).count_ones() != u32::from(bytes[pos]) {
                return Err(Error::Changed);
            }
        }
        let mut disk = Self {
            bytes,
            tracks,
            claimed: HashSet::new(),
        };
        disk.claim([18, 0])?;
        Ok(disk)
    }

    // One ownership set for directory, side sectors and file chains catches
    // loops and cross-linked files, including entries outside the selection.
    fn claim(&mut self, [t, s]: [u8; 2]) -> Result<&[u8]> {
        if t == 0 || t > self.tracks || s >= sectors(t) {
            return Err(Error::Changed);
        }
        let at = position(t, s);
        if !self.claimed.insert(at) {
            return Err(Error::Changed);
        }
        // Extended-track BAM layouts differ. Check the common 35 tracks.
        if t <= 35
            && self.bytes[BAM + 4 * usize::from(t) + 1 + usize::from(s / 8)] & (1 << (s % 8)) != 0
        {
            return Err(Error::Changed);
        }
        Ok(&self.bytes[at..at + 256])
    }
    fn chain(&mut self, mut link: [u8; 2]) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        while link[0] != 0 {
            let sector = self.claim(link)?;
            link = [sector[0], sector[1]];
            if link[0] == 0 && link[1] == 0 {
                return Err(Error::Changed);
            }
            let end = if link[0] == 0 {
                1 + usize::from(link[1])
            } else {
                256
            };
            out.extend_from_slice(&sector[2..end]);
        }
        Ok(out)
    }
}

pub(super) fn visit(file: File, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    let mut disk = Disk::read(file)?;
    let mut link = [18, 1];
    let mut records = Vec::new();
    while link[0] != 0 {
        p.check()?;
        let dir = disk.claim(link)?;
        link = [dir[0], dir[1]];
        for rec in dir.as_chunks::<32>().0 {
            if rec[2] != 0 {
                records.push(*rec);
            }
        }
    }
    for rec in records {
        p.check()?;
        let kind = CbmFileType::from_dos_type(rec[2]);
        // PETSCII slash is a display character. The conversion replaces it
        // with an underscore before the common portable path checks.
        let name = portable(&entry_name(&rec[5..21], kind))?;
        let first = [rec[3], rec[4]];
        let data = if kind == CbmFileType::Del && first == [18, 0] {
            Vec::new()
        } else {
            if rec[2] & 0x80 == 0 || first[0] == 0 {
                return Err(Error::Changed);
            }
            disk.chain(first)?
        };
        if kind == CbmFileType::Rel && rec[21] != 0 {
            let mut side = [rec[21], rec[22]];
            while side[0] != 0 {
                let block = disk.claim(side)?;
                side = [block[0], block[1]];
            }
        }
        mode.entry(
            Entry {
                name,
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
