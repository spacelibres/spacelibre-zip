//! SEA ARC and the method 9 extension. Each member has its own DOS header,
//! CRC and choice of compression. The archive ends with a two-byte marker.
use super::*;
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap},
    io::{BufWriter, Seek, SeekFrom},
};

const LIMIT: u64 = 256 << 20; // also applies to the reader's intermediate RLE stream
const EOF: usize = 256;

fn check(e: &Entry) -> Result<()> {
    if e.dir || e.name.contains('/') {
        return Err(Error::FlatOnly);
    }
    if e.size > LIMIT {
        return Err(Error::Limit);
    }
    let (stem, ext) = e.name.split_once('.').unwrap_or((&e.name, ""));
    if !(1..=8).contains(&stem.len())
        || ext.len() > 3
        || e.name.ends_with('.')
        || !stem
            .bytes()
            .chain(ext.bytes())
            .all(|b| b.is_ascii_alphanumeric() || b"_-!#$%&'()@^~{}".contains(&b))
    {
        return Err(Error::ArcName(e.name.clone()));
    }
    Ok(())
}

// Start a fresh run at each block boundary. Fixed block sizes give identical
// RLE on the sizing and output passes, even when the source delivers short reads.
fn pack_runs(mut data: &[u8], buf: &mut Vec<u8>) {
    buf.clear();
    while let Some(&b) = data.first() {
        buf.push(b);
        if b == 0x90 {
            buf.push(0);
            data = &data[1..];
            continue;
        }
        let n = data.iter().take(255).take_while(|&&v| v == b).count();
        if n >= 4 {
            buf.extend([0x90, n as u8]);
        } else {
            buf.extend_from_slice(&data[1..n]);
        }
        data = &data[n..];
    }
}

#[derive(Default)]
struct Bits {
    acc: u32,
    used: u8,
    size: u64,
}
impl Bits {
    fn put(&mut self, dst: &mut impl Write, code: u16, width: u8) -> io::Result<()> {
        self.acc |= u32::from(code) << self.used;
        self.used += width;
        while self.used >= 8 {
            dst.write_all(&[self.acc as u8])?;
            self.acc >>= 8;
            self.used -= 8;
            self.size += 1;
        }
        Ok(())
    }
    fn finish(&mut self, dst: &mut impl Write) -> io::Result<()> {
        if self.used > 0 {
            self.put(dst, 0, 8 - self.used)?;
        }
        Ok(())
    }
}

struct Tree {
    nodes: Vec<[usize; 2]>,
    codes: [(u16, u8); 257],
    size: u64,
}
impl Tree {
    fn build(mut freq: [u64; 257]) -> Option<Self> {
        freq[EOF] = 1;
        let mut heap: BinaryHeap<_> = freq
            .iter()
            .enumerate()
            .filter(|&(_, &n)| n != 0)
            .map(|(i, &n)| Reverse((n, i)))
            .collect();
        let mut nodes = Vec::new();
        while heap.len() > 1 {
            let Reverse((a, left)) = heap.pop()?;
            let Reverse((b, right)) = heap.pop()?;
            heap.push(Reverse((a + b, 257 + nodes.len())));
            nodes.push([left, right]);
        }
        let mut codes = [(0u16, 0u8); 257];
        let Reverse((_, root)) = heap.pop()?;
        let mut stack = vec![(root, 0u16, 0u8)];
        let mut bits = 0;
        while let Some((i, code, len)) = stack.pop() {
            if i <= EOF {
                codes[i] = (code, len);
                bits += freq[i] * u64::from(len);
            } else {
                // Skip trees beyond classic Squeeze's 16-bit code limit.
                if len >= 16 {
                    return None;
                }
                let [left, right] = nodes[i - 257];
                stack.push((left, code, len + 1));
                stack.push((right, code | (1 << len), len + 1));
            }
        }
        let size = 2 + 4 * nodes.len() as u64 + bits.div_ceil(8);
        Some(Self { nodes, codes, size })
    }
    fn header(&self, dst: &mut impl Write) -> io::Result<()> {
        dst.write_all(&(self.nodes.len() as u16).to_le_bytes())?;
        // ARC numbers internal nodes from the root, leaves from -1 to -257.
        let root = EOF + self.nodes.len();
        for &child in self.nodes.iter().rev().flatten() {
            let wire = if child <= EOF {
                -1 - child as i16
            } else {
                (root - child) as i16
            };
            dst.write_all(&wire.to_le_bytes())?;
        }
        Ok(())
    }
}

struct Lzw {
    dict: HashMap<(u16, u8), u16>,
    prefix: Option<u16>,
    width: u8,
    max: u8,
    bits: Bits,
}
impl Lzw {
    fn new(max: u8) -> Self {
        Self {
            dict: HashMap::with_capacity(1 << max),
            prefix: None,
            width: 9,
            max,
            bits: Bits::default(),
        }
    }
    fn push(&mut self, dst: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
        for &b in bytes {
            if let Some(prefix) = self.prefix {
                if let Some(&code) = self.dict.get(&(prefix, b)) {
                    self.prefix = Some(code);
                    continue;
                }
                self.bits.put(dst, prefix, self.width)?;
                // Code 256 is CLEAR. Freeze a full table. Width changes fall
                // exactly on eight-code boundaries, so no padding is needed.
                let next = 257 + self.dict.len() as u16;
                if next < 1 << self.max {
                    if next == 1 << self.width {
                        self.width += 1;
                    }
                    self.dict.insert((prefix, b), next);
                }
            }
            self.prefix = Some(b.into());
        }
        Ok(())
    }
    fn finish(mut self, dst: &mut impl Write) -> io::Result<u64> {
        if let Some(code) = self.prefix {
            self.bits.put(dst, code, self.width)?;
        }
        self.bits.finish(dst)?;
        Ok(self.bits.size)
    }
}

fn blocks(
    src: &mut impl Read,
    mut size: u64,
    p: &Progress,
    mut visit: impl FnMut(&[u8]) -> io::Result<()>,
) -> Result<()> {
    let mut buf = [0u8; 65536];
    while size != 0 {
        p.check()?;
        let n = size.min(buf.len() as u64) as usize;
        src.read_exact(&mut buf[..n])?;
        visit(&buf[..n])?;
        size -= n as u64;
    }
    if src.read(&mut [0])? != 0 {
        return Err(Error::Changed);
    }
    Ok(())
}

fn member(
    dst: &mut impl Write,
    src: &mut impl Read,
    size: u64,
    level: i64,
    crc: &mut crc16::State<crc16::ARC>,
    p: &Progress,
) -> Result<u8> {
    if level == 0 || size < 4 {
        blocks(src, size, p, |raw| {
            crc.update(raw);
            dst.write_all(raw)
        })?;
        return Ok(2);
    }
    // Keep one stable copy, spilling to disk for larger members. Count
    // candidates without allocating their encoded payloads.
    let mut copy = tempfile::spooled_tempfile(4 << 20);
    let mut buf = Vec::new();
    let mut freq = [0u64; 257];
    let mut packed = 0;
    let mut trials = (level >= 9).then(|| (Lzw::new(12), Lzw::new(13)));
    blocks(src, size, p, |raw| {
        crc.update(raw);
        copy.write_all(raw)?;
        pack_runs(raw, &mut buf);
        packed += buf.len() as u64;
        if level >= 6 {
            for &b in &buf {
                freq[b as usize] += 1;
            }
        }
        if let Some((crunch, squash)) = &mut trials {
            crunch.push(&mut io::sink(), &buf)?;
            squash.push(&mut io::sink(), raw)?;
        }
        Ok(())
    })?;
    let tree = if level >= 6 && packed <= LIMIT {
        Tree::build(freq)
    } else {
        None
    };
    let mut best = (size, 2);
    best = best.min((packed, 3));
    if let Some(t) = &tree {
        best = best.min((t.size, 4));
    }
    if let Some((crunch, squash)) = trials {
        if packed <= LIMIT {
            best = best.min((1 + crunch.finish(&mut io::sink())?, 8));
        }
        best = best.min((squash.finish(&mut io::sink())?, 9));
    }
    copy.rewind()?;
    let method = best.1;
    match method {
        2 => blocks(&mut copy, size, p, |raw| dst.write_all(raw))?,
        3 => blocks(&mut copy, size, p, |raw| {
            pack_runs(raw, &mut buf);
            dst.write_all(&buf)
        })?,
        4 => {
            let t = tree.ok_or(Error::Changed)?;
            t.header(dst)?;
            let mut bits = Bits::default();
            blocks(&mut copy, size, p, |raw| {
                pack_runs(raw, &mut buf);
                for &b in &buf {
                    let (code, width) = t.codes[b as usize];
                    bits.put(dst, code, width)?;
                }
                Ok(())
            })?;
            let (code, width) = t.codes[EOF];
            bits.put(dst, code, width)?;
            bits.finish(dst)?;
        }
        _ => {
            let mut lzw = Lzw::new(if method == 8 { 12 } else { 13 });
            if method == 8 {
                dst.write_all(&[12])?;
            }
            blocks(&mut copy, size, p, |raw| {
                if method == 8 {
                    pack_runs(raw, &mut buf);
                    lzw.push(dst, &buf)
                } else {
                    lzw.push(dst, raw)
                }
            })?;
            lzw.finish(dst)?;
        }
    }
    Ok(method)
}

pub(super) fn write(
    out: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    level: i64,
    p: &Progress,
) -> Result<()> {
    for e in entries {
        check(e)?;
    }
    let mut dst = BufWriter::new(out);
    for (e, path) in entries.iter().zip(paths) {
        p.check()?;
        let mut src = pack::input(path, e, p)?;
        let mut crc = crc16::State::<crc16::ARC>::new();
        let start = dst.stream_position()?;
        let mut header = [0u8; 29];
        dst.write_all(&header)?;
        let method = member(&mut dst, &mut src, e.size, level, &mut crc, p)?;
        let end = dst.stream_position()?;
        let len = end - start - header.len() as u64;
        if len > e.size {
            return Err(Error::Changed);
        }
        header[0] = 0x1a;
        header[1] = method;
        header[2..2 + e.name.len()].copy_from_slice(e.name.as_bytes());
        header[15..19].copy_from_slice(&(len as u32).to_le_bytes());
        let dt = fs::metadata(path)?
            .modified()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .and_then(|d| time::OffsetDateTime::from_unix_timestamp(d.as_secs() as i64).ok());
        if let Some(dt) = dt.filter(|dt| (1980..=2107).contains(&dt.year())) {
            let date =
                ((dt.year() as u16 - 1980) << 9) | ((dt.month() as u16) << 5) | dt.day() as u16;
            let clock =
                ((dt.hour() as u16) << 11) | ((dt.minute() as u16) << 5) | (dt.second() as u16 / 2);
            header[19..21].copy_from_slice(&date.to_le_bytes());
            header[21..23].copy_from_slice(&clock.to_le_bytes());
        } else {
            header[19..21].copy_from_slice(&33u16.to_le_bytes()); // 1980-01-01
        }
        header[23..25].copy_from_slice(&crc.get().to_le_bytes());
        header[25..].copy_from_slice(&(e.size as u32).to_le_bytes());
        dst.seek(SeekFrom::Start(start))?;
        dst.write_all(&header)?;
        dst.seek(SeekFrom::Start(end))?;
    }
    dst.write_all(&[0x1a, 0])?;
    dst.flush()?;
    Ok(())
}
