//! AmigaDOS filesystems on unpartitioned media. Big-endian words,
//! additive metadata checksums and 72 hash buckets per directory.
use super::*;
use std::collections::HashMap;

type Block = [u8; 512];
const BITS: usize = 127 * 32;
const FILE: usize = 0xffff_fffd;
fn put(block: &mut Block, index: usize, value: usize) {
    block[index * 4..index * 4 + 4].copy_from_slice(&(value as u32).to_be_bytes());
}
fn get(block: &Block, index: usize) -> usize {
    u32::from_be_bytes(block[index * 4..index * 4 + 4].try_into().unwrap()) as usize
}
fn checksum(block: &mut Block, word: usize) {
    put(block, word, 0);
    let sum = block.as_chunks::<4>().0.iter().fold(0u32, |sum, chunk| {
        sum.wrapping_add(u32::from_be_bytes(*chunk))
    });
    put(block, word, sum.wrapping_neg() as usize);
}
fn set_name(block: &mut Block, name: &[u8]) {
    block[432] = name.len() as u8;
    block[433..433 + name.len()].copy_from_slice(name);
}

struct Disk {
    blocks: Vec<Block>,
    root: usize,
    maps: usize,
    cursor: usize,
    ofs: bool,
}

impl Disk {
    fn new(ofs: bool, count: usize) -> Self {
        let root = count / 2;
        let maps = (count - 2).div_ceil(BITS);
        let mut blocks = vec![[0; 512]; count];
        blocks[0][..3].copy_from_slice(b"DOS");
        blocks[0][3] = u8::from(!ofs);
        put(&mut blocks[0], 2, root);
        // No boot code. The bitmap does not describe the two boot blocks.
        let rb = &mut blocks[root];
        put(rb, 0, 2);
        put(rb, 3, 72);
        put(rb, 78, 0xffff_ffff);
        for i in 0..maps {
            put(rb, 79 + i, root + 1 + i);
        }
        set_name(rb, b"SpaceLibre");
        put(rb, 127, 1);
        Self {
            blocks,
            root,
            maps,
            cursor: 2,
            ofs,
        }
    }
    fn allocate(&mut self) -> Result<usize> {
        if self.cursor == self.root {
            self.cursor += 1 + self.maps;
        }
        if self.cursor >= self.blocks.len() {
            return Err(Error::Limit);
        }
        self.cursor += 1;
        Ok(self.cursor - 1)
    }
    fn finish(mut self) -> Vec<Block> {
        // Allocations are sequential except for the root and bitmap pages.
        for block in self.cursor..self.blocks.len() {
            if (self.root..=self.root + self.maps).contains(&block) {
                continue;
            }
            let bit = block - 2;
            let map = &mut self.blocks[self.root + 1 + bit / BITS];
            let word = 1 + bit % BITS / 32;
            let mask = get(map, word) | (1 << (bit % 32));
            put(map, word, mask);
        }
        for i in 1..=self.maps {
            checksum(&mut self.blocks[self.root + i], 0);
        }
        checksum(&mut self.blocks[self.root], 5);
        self.blocks
    }
    fn header(&mut self, parent: usize, name: &[u8], dir: bool) -> Result<usize> {
        let id = self.allocate()?;
        let hash = name.iter().fold(name.len(), |h, c| {
            (13 * h + usize::from(c.to_ascii_uppercase())) & 0x7ff
        });
        let bucket = 6 + hash % 72;
        let chain = get(&self.blocks[parent], bucket);
        put(&mut self.blocks[parent], bucket, id);
        checksum(&mut self.blocks[parent], 5);
        let b = &mut self.blocks[id];
        put(b, 0, 2);
        put(b, 1, id);
        set_name(b, name);
        put(b, 124, chain);
        put(b, 125, parent);
        put(b, 127, if dir { 2 } else { FILE });
        checksum(b, 5);
        Ok(id)
    }
    fn file(&mut self, id: usize, e: &Entry, path: &Path, p: &Progress) -> Result<()> {
        let payload = if self.ofs { 488 } else { 512 };
        if e.size > self.blocks.len() as u64 * payload {
            return Err(Error::Limit);
        }
        let mut src = pack::input(path, e, p)?;
        let data = (0..e.size.div_ceil(payload))
            .map(|_| self.allocate())
            .collect::<Result<Vec<_>>>()?;
        let mut table = id;
        put(&mut self.blocks[id], 81, e.size as usize);
        put(&mut self.blocks[id], 4, data.first().copied().unwrap_or(0));
        for (i, &block) in data.iter().enumerate() {
            if i != 0 && i % 72 == 0 {
                let next = self.allocate()?;
                put(&mut self.blocks[table], 126, next);
                checksum(&mut self.blocks[table], 5);
                table = next;
                let b = &mut self.blocks[table];
                put(b, 0, 16);
                put(b, 1, table);
                put(b, 125, id);
                put(b, 127, FILE);
            }
            put(&mut self.blocks[table], 2, 1 + i % 72);
            put(&mut self.blocks[table], 77 - i % 72, block);
            let b = &mut self.blocks[block];
            let n = (e.size - i as u64 * payload).min(payload) as usize;
            if self.ofs {
                put(b, 0, 8);
                put(b, 1, id);
                put(b, 2, i + 1);
                put(b, 3, n);
                put(b, 4, data.get(i + 1).copied().unwrap_or(0));
                src.read_exact(&mut b[24..24 + n])?;
                checksum(b, 5);
            } else {
                src.read_exact(&mut b[..n])?;
            }
        }
        checksum(&mut self.blocks[table], 5);
        if src.read(&mut [0])? != 0 {
            return Err(Error::Changed);
        }
        Ok(())
    }
}

pub(super) fn write(
    out: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    kind: Kind,
    level: i64,
    p: &Progress,
) -> Result<()> {
    // Both floppy sizes need two boot blocks, a root and one bitmap.
    // Each directory needs a header, each file a header and an additional
    // pointer block for every 72 data blocks after the first group.
    let blocks = match kind {
        Kind::Hdf => 8192,
        Kind::Adf => 1760,
        Kind::Dms => {
            let needed = entries.iter().fold(4u64, |sum, e| {
                let n = e.size.div_ceil(488);
                sum + n + n.div_ceil(72).max(1)
            });
            match needed {
                ..=1760 => 1760,
                1761..=3520 => 3520,
                _ => return Err(Error::Limit),
            }
        }
        _ => return Err(Error::Unsupported),
    };
    let mut disk = Disk::new(kind != Kind::Hdf, blocks);
    let mut dirs = HashMap::from([("", disk.root)]);
    let mut names = HashSet::new();
    for (e, path) in entries.iter().zip(paths) {
        p.check()?;
        let (prefix, stem) = e.name.rsplit_once('/').unwrap_or(("", &e.name));
        let parent = *dirs.get(prefix).ok_or(Error::Changed)?;
        let name = stem
            .chars()
            .map(|c| u8::try_from(c).map_err(|_| Error::LatinOnly(e.name.clone())))
            .collect::<Result<Vec<_>>>()?;
        if !(1..=30).contains(&name.len()) {
            return Err(Error::AmigaName(e.name.clone()));
        }
        if !names.insert((parent, stem.to_ascii_uppercase())) {
            return Err(Error::Duplicate(e.name.clone()));
        }
        let id = disk.header(parent, &name, e.dir)?;
        if e.dir {
            dirs.insert(e.name.as_str(), id);
        } else {
            disk.file(id, e, path, p)?;
        }
    }
    let image = disk.finish();
    if kind == Kind::Dms {
        return dms::write(out, image.as_flattened(), level, p);
    }
    for chunk in image.chunks(128) {
        p.check()?;
        out.write_all(chunk.as_flattened())?;
    }
    Ok(())
}
