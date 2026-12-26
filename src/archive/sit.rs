//! Classic StuffIt and StuffIt 5.
use super::{extended::Mode, *};
use encoding_rs::MACINTOSH;
use std::{
    cmp::Reverse,
    collections::BinaryHeap,
    io::{Seek, SeekFrom},
};

const MAX_FORK: usize = 64 << 20;
fn crc(data: &[u8]) -> u16 {
    let mut n = 0u16;
    for &b in data {
        n ^= b as u16;
        for _ in 0..8 {
            n = if n & 1 != 0 {
                (n >> 1) ^ 0xa001
            } else {
                n >> 1
            };
        }
    }
    n
}
fn word(b: &[u8], i: usize) -> u16 {
    u16::from_be_bytes(b[i..i + 2].try_into().unwrap())
}
fn long(b: &[u8], i: usize) -> usize {
    u32::from_be_bytes(b[i..i + 4].try_into().unwrap()) as usize
}

struct Bits {
    data: Vec<u8>,
    n: usize,
}
impl Bits {
    fn push(&mut self, b: bool) {
        if self.n.is_multiple_of(8) {
            self.data.push(0)
        }
        if b {
            self.data[self.n / 8] |= 128 >> (self.n % 8)
        }
        self.n += 1;
    }
}

// Classic method 1 uses the preceding byte. The count includes that byte.
fn unrle(mut src: &[u8], len: usize) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(len);
    while let Some((&b, rest)) = src.split_first() {
        src = rest;
        if b == 0x90 {
            let (&n, rest) = src.split_first().ok_or(Error::Changed)?;
            src = rest;
            if n == 0 {
                out.push(b)
            } else {
                let last = *out.last().ok_or(Error::Changed)?;
                let end = out.len() + n as usize - 1;
                if end > len {
                    return Err(Error::Changed);
                }
                out.resize(end, last);
            }
        } else {
            out.push(b)
        }
        if out.len() > len {
            return Err(Error::Changed);
        }
    }
    if out.len() != len {
        return Err(Error::Changed);
    }
    Ok(out)
}
pub(super) fn rle(bytes: &[u8], best: usize, p: &Progress) -> Result<Option<Vec<u8>>> {
    let mut out = vec![];
    for (i, run) in bytes.chunk_by(|a, b| a == b).enumerate() {
        if i % 65536 == 0 {
            p.check()?;
        }
        let b = run[0];
        out.push(b);
        if b == 0x90 {
            out.push(0);
        }
        let mut remaining = run.len() - 1;
        while remaining > 0 {
            let n = remaining.min(254);
            if n >= 3 || b == 0x90 {
                out.extend([0x90, (n + 1) as u8]);
            } else {
                out.resize(out.len() + n, b)
            }
            remaining -= n;
        }
        if out.len() >= best {
            return Ok(None);
        }
    }
    Ok((out.len() < best).then_some(out))
}

// Classic method 3 stores a preorder tree, followed by MSB-first codes.
fn compress(bytes: &[u8], p: &Progress) -> Result<Option<Vec<u8>>> {
    if bytes.len() < 8 {
        return Ok(None);
    }
    let mut freq = [0usize; 256];
    for &b in bytes {
        freq[b as usize] += 1;
    }
    let mut queue = BinaryHeap::new();
    for (i, &n) in freq.iter().enumerate() {
        if n > 0 {
            queue.push(Reverse((n, i)))
        }
    }
    let mut nodes = vec![];
    while queue.len() > 1 {
        let Reverse((x, left)) = queue.pop().unwrap();
        let Reverse((y, right)) = queue.pop().unwrap();
        queue.push(Reverse((x + y, nodes.len() + 256)));
        nodes.push((left, right));
    }
    let mut codes = vec![Vec::new(); 256];
    let mut bits = Bits { data: vec![], n: 0 };
    let Reverse((_, root)) = queue.pop().unwrap();
    let mut stack = vec![(root, vec![])];
    while let Some((node, mut prefix)) = stack.pop() {
        bits.push(node < 256);
        if node < 256 {
            for i in (0..8).rev() {
                bits.push(node & (1 << i) != 0);
            }
            codes[node] = prefix;
        } else {
            let (a, b) = nodes[node - 256];
            let mut right = prefix.clone();
            right.push(true);
            prefix.push(false);
            stack.push((b, right));
            stack.push((a, prefix));
        }
    }
    let cost = bits.n
        + freq
            .iter()
            .zip(&codes)
            .map(|(n, c)| n * c.len())
            .sum::<usize>();
    if cost.div_ceil(8) >= bytes.len() {
        return Ok(None);
    }
    for part in bytes.chunks(65536) {
        p.check()?;
        for &b in part {
            for &bit in &codes[b as usize] {
                bits.push(bit)
            }
        }
    }
    Ok(Some(bits.data))
}

fn header(name: &str, method: u8, orig: &[u8], compressed: usize) -> Result<[u8; 112]> {
    let (encoded, _, bad) = MACINTOSH.encode(name);
    if bad || encoded.is_empty() || encoded.len() > 31 {
        return Err(Error::MacName(name.into()));
    }
    let mut h = [0u8; 112];
    h[0] = if method >= 32 { method } else { 0 };
    h[1] = method;
    h[2] = encoded.len() as u8;
    h[3..3 + encoded.len()].copy_from_slice(&encoded);
    h[66..74].copy_from_slice(b"????????");
    h[88..92].copy_from_slice(&(orig.len() as u32).to_be_bytes());
    h[96..100].copy_from_slice(&(compressed as u32).to_be_bytes());
    h[102..104].copy_from_slice(&crc(orig).to_be_bytes());
    let checksum = crc(&h[..110]);
    h[110..].copy_from_slice(&checksum.to_be_bytes());
    Ok(h)
}
pub(super) fn write(
    out: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    p: &Progress,
) -> Result<()> {
    let roots = u16::try_from(entries.iter().filter(|e| !e.name.contains('/')).count())
        .map_err(|_| Error::Limit)?;
    out.write_all(b"SIT!")?;
    out.write_all(&roots.to_be_bytes())?;
    out.write_all(b"\0\0\0\0rLau\x01\0\0\0\0\0\0\0")?;
    let mut dirs: Vec<&str> = vec![];
    for (e, path) in entries.iter().zip(paths) {
        p.check()?;
        let mut parts = e.name.split('/').collect::<Vec<_>>();
        let name = parts.pop().unwrap();
        while dirs.len() > parts.len() {
            out.write_all(&header(dirs.pop().unwrap(), 33, &[], 0)?)?;
        }
        if dirs != parts {
            return Err(Error::Changed);
        }
        if e.dir {
            out.write_all(&header(name, 32, &[], 0)?)?;
            dirs.push(name);
        } else {
            if e.size > MAX_FORK as u64 {
                return Err(Error::Limit);
            }
            let mut bytes = vec![0; e.size as usize];
            pack::input(path, e, p)?.read_exact(&mut bytes)?;
            let packed = compress(&bytes, p)?;
            let best = packed.as_deref().unwrap_or(&bytes);
            let runs = rle(&bytes, best.len(), p)?;
            let data = runs.as_deref().unwrap_or(best);
            out.write_all(&header(
                name,
                if runs.is_some() {
                    1
                } else if packed.is_some() {
                    3
                } else {
                    0
                },
                &bytes,
                data.len(),
            )?)?;
            out.write_all(data)?;
        }
    }
    for name in dirs.into_iter().rev() {
        out.write_all(&header(name, 33, &[], 0)?)?;
    }
    let len = u32::try_from(out.stream_position()?).map_err(|_| Error::Limit)?;
    out.seek(SeekFrom::Start(6))?;
    out.write_all(&len.to_be_bytes())?;
    Ok(())
}

struct Fork {
    method: u8,
    len: usize,
    packed: usize,
    checksum: u16,
}
impl Fork {
    fn read(self, src: &mut impl Read, name: String, v5: bool, mode: &mut Mode<'_>) -> Result<()> {
        if self.len > MAX_FORK || self.packed > MAX_FORK {
            return Err(Error::Limit);
        }
        if !matches!(
            (v5, self.method),
            (_, 0 | 13 | 14) | (false, 1..=3) | (true, 15)
        ) {
            return Err(Error::Unsupported);
        }
        if self.method == 0 && self.len != self.packed {
            return Err(Error::Changed);
        }
        let e = Entry {
            name,
            dir: false,
            size: self.len as u64,
            packed: Some(self.packed as u64),
            encrypted: false,
        };
        if !mode.wants(&e.name)? {
            if io::copy(&mut src.take(self.packed as u64), &mut io::sink())? != self.packed as u64 {
                return Err(Error::Changed);
            }
            return mode.entry(e, &mut io::empty());
        }
        let mut raw = vec![0; self.packed];
        src.read_exact(&mut raw)?;
        let bytes = match (v5, self.method) {
            (_, 0) => raw,
            (false, 1) => unrle(&raw, self.len)?,
            (true, 14) => {
                let mut data = vec![];
                flate2::read::DeflateDecoder::new(raw.as_slice())
                    .take(self.len as u64 + 1)
                    .read_to_end(&mut data)?;
                data
            }
            _ => {
                let entry = stuffit::SitEntry {
                    format: if v5 {
                        stuffit::ArchiveFormat::Sit5
                    } else {
                        stuffit::ArchiveFormat::Classic
                    },
                    data_method: self.method,
                    data_fork: raw,
                    data_ulen: self.len as u32,
                    is_compressed: true,
                    ..Default::default()
                };
                entry.decompressed_forks().map_err(extended::other)?.0
            }
        };
        if bytes.len() != self.len || crc(&bytes) != self.checksum {
            return Err(Error::Changed);
        }
        mode.entry(e, &mut bytes.as_slice())
    }
}
fn component(bytes: &[u8]) -> Result<String> {
    let text = MACINTOSH.decode_without_bom_handling(bytes).0;
    if text.contains(['/', '\\']) {
        return Err(Error::Unsafe(text.into_owned()));
    }
    portable(&text)
}
fn directory(name: String, mode: &mut Mode<'_>) -> Result<()> {
    mode.entry(
        Entry {
            name,
            dir: true,
            size: 0,
            packed: Some(0),
            encrypted: false,
        },
        &mut io::empty(),
    )
}
pub(super) fn visit(mut file: File, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    let mut first = [0];
    file.read_exact(&mut first)?;
    file.rewind()?;
    if first == [0] {
        file = macbinary::unwrap_sit(file, p)?;
    }
    let length = file.metadata()?.len();
    let mut src = BufReader::new(file);
    let mut head = [0; 22];
    src.read_exact(&mut head)?;
    if head.starts_with(b"StuffIt ") {
        src.rewind()?;
        return sit5(src, length, p, mode);
    }
    if !matches!(&head[..4], b"SIT!" | b"STi4") || long(&head, 6) as u64 != length {
        return Err(Error::Changed);
    }
    let mut dirs = vec![];
    let mut roots = 0;
    while src.stream_position()? < length {
        p.check()?;
        let mut h = [0; 112];
        src.read_exact(&mut h)?;
        if crc(&h[..110]) != word(&h, 110) || h[2] > 31 {
            return Err(Error::Changed);
        }
        if h[0] == 33 || h[1] == 33 {
            if dirs.pop().is_none() || h[84..100] != [0; 16] {
                return Err(Error::Changed);
            }
            continue;
        }
        let part = component(&h[3..3 + h[2] as usize])?;
        let name = if dirs.is_empty() {
            roots += 1;
            part.clone()
        } else {
            format!("{}/{part}", dirs.join("/"))
        };
        if h[0] == 32 || h[1] == 32 {
            if dirs.len() >= 127 || h[84..100] != [0; 16] {
                return Err(Error::Changed);
            }
            directory(name, mode)?;
            dirs.push(part);
        } else {
            for i in 0..2 {
                let fork = Fork {
                    method: h[i],
                    len: long(&h, 84 + i * 4),
                    packed: long(&h, 92 + i * 4),
                    checksum: word(&h, 100 + i * 2),
                };
                if i == 0 && fork.len == 0 && fork.packed == 0 {
                    continue;
                }
                fork.read(
                    &mut src,
                    if i == 0 {
                        format!("{name}.rsrc")
                    } else {
                        name.clone()
                    },
                    false,
                    mode,
                )?;
            }
        }
    }
    if !dirs.is_empty() || roots != word(&head, 4) as usize {
        return Err(Error::Changed);
    }
    Ok(())
}
// Only the contiguous SIT5 layout. Do not follow arbitrary next-entry offsets.
fn sit5(mut src: BufReader<File>, length: u64, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    let mut h = [0; 94];
    src.read_exact(&mut h)?;
    if h[82] != 5 || h[83] != 16 || long(&h, 84) as u64 != length {
        return Err(Error::Unsupported);
    }
    let start = long(&h, 88) as u64;
    if !(94..=length).contains(&start) {
        return Err(Error::Changed);
    }
    src.seek(SeekFrom::Start(start))?;
    let mut remaining = word(&h, 92) as usize;
    let mut dirs = std::collections::HashMap::new();
    while remaining != 0 {
        p.check()?;
        remaining -= 1;
        let offset = src.stream_position()?;
        let mut h = [0; 48];
        src.read_exact(&mut h)?;
        if h[..4] != [0xa5; 4] || h[9] & !0x40 != 0 {
            return Err(Error::Unsupported);
        }
        let size = word(&h, 6) as usize;
        let n = word(&h, 30) as usize;
        if n == 0 || n + 48 > size {
            return Err(Error::Changed);
        }
        let mut raw = vec![0; n];
        src.read_exact(&mut raw)?;
        let part = component(&raw)?;
        let name = match long(&h, 26) {
            0 => part,
            key => format!("{}/{part}", dirs.get(&key).ok_or(Error::Changed)?),
        };
        portable(&name)?;
        src.seek(SeekFrom::Start(offset + size as u64))?;
        let mut meta = [0; 36];
        src.read_exact(&mut meta[..if h[4] == 1 { 36 } else { 32 }])?;
        if h[9] & 64 != 0 {
            remaining += word(&h, 46) as usize;
            dirs.insert(offset as usize, name.clone());
            directory(name, mode)?;
            continue;
        }
        if h[47] != 0 {
            return Err(Error::Unsupported);
        }
        if word(&meta, 0) & 1 != 0 {
            let mut r = [0; 14];
            src.read_exact(&mut r)?;
            if r[13] != 0 {
                return Err(Error::Unsupported);
            }
            Fork {
                method: r[12],
                len: long(&r, 0),
                packed: long(&r, 4),
                checksum: word(&r, 8),
            }
            .read(&mut src, format!("{name}.rsrc"), true, mode)?;
        }
        Fork {
            method: h[46],
            len: long(&h, 34),
            packed: long(&h, 38),
            checksum: word(&h, 42),
        }
        .read(&mut src, name, true, mode)?;
    }
    if src.stream_position()? != length {
        return Err(Error::Changed);
    }
    Ok(())
}

#[test]
fn rle90_vectors() {
    assert_eq!(
        unrle(&[65, 0x90, 4, 0x90, 0, 0x90, 2], 6).unwrap(),
        [65, 65, 65, 65, 0x90, 0x90]
    );
    for data in [&[0x90, 4][..], &[65, 0x90], &[65, 0x90, 255]] {
        assert!(unrle(data, 4).is_err());
    }
}

#[test]
fn both_forks_are_restored() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("mac.sit");
    let mut bytes = b"SIT!\0\x01\0\0\0\x8drLau\x01\0\0\0\0\0\0\0".to_vec();
    let mut h = header("both", 0, b"data", 4).unwrap();
    h[87] = 3;
    h[95] = 3;
    h[100..102].copy_from_slice(&crc(b"res").to_be_bytes());
    let checksum = crc(&h[..110]);
    h[110..].copy_from_slice(&checksum.to_be_bytes());
    bytes.extend(h);
    bytes.extend(b"resdata");
    std::fs::write(&path, bytes).unwrap();
    let p = Progress::default();
    let cat = inspect(&path, "", &p).unwrap();
    let dir = unpack(&path, &cat, "", &Default::default(), Some(tmp.path()), &p)
        .unwrap()
        .unwrap();
    assert_eq!(std::fs::read(dir.join("both.rsrc")).unwrap(), b"res");
    assert_eq!(std::fs::read(dir.join("both")).unwrap(), b"data");
}
