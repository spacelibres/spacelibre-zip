//! ZPAQ streaming archives, one segment per block. Recognize specific model
//! descriptors rather than executing archive-supplied ZPAQL programs.
use super::{extended::Mode, *};
pub(super) mod journal;
use sha1::{Digest, Sha1};
use std::io::{BufRead, BufWriter, Seek};

pub(super) const TAG: &[u8; 16] = b"7kSt\xa0\x31\x83\xd3\x8c\xb2\x28\xb0\xd3zPQ";
// s0.0c64.1.255: a single direct CM keyed by previous byte and bit prefix.
const CM: &[u8] = &[
    9, 16, 0, 0, 1, 2, 16, 63, 0, 18, 104, 135, 255, 88, 114, 95, 0, 52, 74, 68, 60, 56, 0,
];
const RAW: &[u8] = &[0; 7];
const LIMIT: usize = 64 << 20;

fn read<const N: usize>(src: &mut impl Read) -> Result<[u8; N]> {
    let mut b = [0; N];
    src.read_exact(&mut b)?;
    Ok(b)
}
fn field(src: &mut impl BufRead) -> Result<Vec<u8>> {
    let mut b = vec![];
    src.take(65537).read_until(0, &mut b)?;
    if b.pop() != Some(0) {
        return Err(Error::Changed);
    }
    Ok(b)
}

// ZPAQ quantizes predictions through stretch and squash, even with one CM.
static PROBS: std::sync::LazyLock<Vec<u32>> = std::sync::LazyLock::new(|| {
    (0..32768)
        .map(|i| {
            let x = i as f64;
            let logit = (((x + 0.5) / (32767.5 - x)).ln() * 64.).round();
            let q = (32768.0 / (1. + (-logit / 64.).exp())) as u32;
            q * 2 + 1
        })
        .collect()
});

struct Model {
    cells: Vec<u32>,
    limit: u32,
    previous: usize,
    order_one: bool,
}
impl Model {
    fn new(desc: &[u8]) -> Result<Self> {
        let order_one = match desc {
            [
                9,
                16,
                0,
                0,
                1,
                2,
                9..=18,
                _,
                0,
                18,
                104,
                135,
                255,
                88,
                114,
                95,
                0,
                52,
                74,
                68,
                60,
                56,
                0,
            ] => true,
            [
                9,
                16,
                0,
                0,
                1,
                2,
                9..=18,
                _,
                0,
                18,
                104,
                135,
                255,
                88,
                114,
                95,
                0,
                52,
                56,
                0,
            ] => false,
            _ => return Err(Error::Unsupported),
        };
        Ok(Self {
            cells: vec![1 << 31; 1 << desc[6]],
            limit: desc[7] as u32 * 4,
            previous: 0,
            order_one,
        })
    }
    fn byte(&mut self, mut bit: impl FnMut(u32, u32) -> Result<u32>, input: u8) -> Result<u8> {
        let mut prefix = 1;
        let mut byte = 0u32;
        for shift in (0..8).rev() {
            let idx = (self.previous ^ prefix) & (self.cells.len() - 1);
            let state = &mut self.cells[idx];
            let prob = *state >> 17;
            let y = bit(PROBS[prob as usize], u32::from(input >> shift) & 1)?;
            let count = *state & 1023;
            let rate = (1 << 17) / (2 * count + 3) * 2;
            let delta = (y * 32767).wrapping_sub(prob).wrapping_mul(rate) & !1023;
            *state = state
                .wrapping_add(delta)
                .wrapping_add(u32::from(count < self.limit));
            byte = byte * 2 + y;
            prefix = if shift == 4 {
                (byte as usize + 16) * 16 + 1
            } else {
                (prefix & 0x1f0) | ((prefix * 2 + y as usize) & 15)
            };
        }
        if self.order_one {
            self.previous = (byte as usize + 512) * 773;
        }
        Ok(byte as u8)
    }
}

struct Range {
    lo: u32,
    hi: u32,
}
impl Range {
    fn new() -> Self {
        Self {
            lo: 1,
            hi: u32::MAX,
        }
    }
    fn split(&self, prob: u32) -> u32 {
        self.lo + (((self.hi - self.lo) as u64 * prob as u64) >> 16) as u32
    }
    fn update(
        &mut self,
        mid: u32,
        y: u32,
        mut transfer: impl FnMut(u8) -> Result<()>,
    ) -> Result<u32> {
        if y == 1 {
            self.hi = mid;
        } else {
            self.lo = mid + 1;
        }
        while (self.hi ^ self.lo) < 1 << 24 {
            transfer((self.hi >> 24) as u8)?;
            self.lo = (self.lo << 8).max(1);
            self.hi = (self.hi << 8) | 255;
        }
        Ok(y)
    }
}
fn encode(bytes: &[u8], p: &Progress) -> Result<Option<Vec<u8>>> {
    if bytes.len() < 96 {
        return Ok(None);
    }
    let mut model = Model::new(CM)?;
    let mut out = vec![];
    let mut range = Range::new();
    for (i, byte) in std::iter::once(0).chain(bytes.iter().copied()).enumerate() {
        if i % 16384 == 0 {
            p.check()?;
            if out.len() >= bytes.len() {
                return Ok(None);
            }
        }
        let mut bit = |prob, y| {
            range.update(range.split(prob), y, |b| {
                out.push(b);
                Ok(())
            })
        };
        bit(0, 0)?;
        model.byte(bit, byte)?;
    }
    range.update(range.split(0), 1, |b| {
        out.push(b);
        Ok(())
    })?;
    Ok((out.len() + CM.len() < bytes.len() + RAW.len()).then_some(out))
}
fn decode(src: &mut impl Read, desc: &[u8], level: u8, p: &Progress) -> Result<Vec<u8>> {
    let mut out = vec![];
    if level == 2 && desc.len() >= 7 && desc[4..6] == [0, 0] && desc.last() == Some(&0) {
        loop {
            p.check()?;
            let len = u32::from_be_bytes(read(src)?) as usize;
            if len == 0 {
                break;
            }
            if len > LIMIT + 1 - out.len() {
                return Err(Error::Limit);
            }
            let old = out.len();
            out.resize(old + len, 0);
            src.read_exact(&mut out[old..])?;
        }
    } else if level == 1 {
        let mut model = Model::new(desc)?;
        let mut range = Range::new();
        let mut code = u32::from_be_bytes(read(src)?);
        loop {
            if out.len() % 16384 == 0 {
                p.check()?
            }
            let mut bit = |prob, _| {
                if !(range.lo..=range.hi).contains(&code) {
                    return Err(Error::Changed);
                }
                let mid = range.split(prob);
                range.update(mid, u32::from(code <= mid), |_| {
                    code = code << 8 | read::<1>(src)?[0] as u32;
                    Ok(())
                })
            };
            if bit(0, 0)? == 1 {
                break;
            }
            if out.len() > LIMIT {
                return Err(Error::Limit);
            }
            out.push(model.byte(bit, 0)?);
        }
        if code != 0 {
            return Err(Error::Changed);
        }
    } else {
        return Err(Error::Unsupported);
    }
    match out.first() {
        Some(0) => Ok(out),
        Some(1) => journal::lz77(&out, p),
        _ => Err(Error::Unsupported),
    }
}

pub(super) fn write(
    file: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    p: &Progress,
) -> Result<()> {
    let mut dst = BufWriter::new(file);
    for (e, path) in entries.iter().zip(paths) {
        p.check()?;
        let name = if e.dir {
            format!("{}/", e.name)
        } else {
            e.name.clone()
        };
        if name.len() > 65536 {
            return Err(Error::Limit);
        }
        let mut input = if e.dir {
            None
        } else {
            Some(pack::input(path, e, p)?)
        };
        let mut left = e.size;
        let mut first = true;
        loop {
            let n = left.min(8 << 20) as usize;
            let mut bytes = vec![0; n];
            if let Some(r) = &mut input {
                r.read_exact(&mut bytes)?;
            }
            let packed = encode(&bytes, p)?;
            let (level, desc) = if packed.is_some() { (1, CM) } else { (2, RAW) };
            dst.write_all(TAG)?;
            dst.write_all(&[level, 1, desc.len() as u8, 0])?;
            dst.write_all(desc)?;
            dst.write_all(&[1])?;
            if first {
                dst.write_all(name.as_bytes())?
            }
            write!(dst, "\0{n}\0\0")?;
            if let Some(data) = packed {
                dst.write_all(&data)?
            } else {
                dst.write_all(&((n + 1) as u32).to_be_bytes())?;
                dst.write_all(&[0])?;
                dst.write_all(&bytes)?;
            }
            dst.write_all(&[0, 0, 0, 0, 253])?;
            dst.write_all(&Sha1::digest(&bytes))?;
            dst.write_all(&[255])?;
            left -= n as u64;
            if left == 0 {
                break;
            }
            first = false;
        }
    }
    dst.flush()?;
    Ok(())
}

struct Member {
    entry: Entry,
    spool: Option<File>,
}
impl Member {
    fn finish(self, mode: &mut Mode<'_>) -> Result<()> {
        if let Some(mut f) = self.spool {
            f.rewind()?;
            mode.entry(self.entry, &mut f)
        } else {
            mode.entry(self.entry, &mut io::empty())
        }
    }
}
struct Block {
    name: String,
    data: Vec<u8>,
    journal: bool,
    packed: u64,
}
fn block(mut src: &mut BufReader<File>, p: &Progress) -> Result<Block> {
    let start = src.stream_position()?;
    p.check()?;
    if &read::<16>(&mut src)? != TAG {
        return Err(Error::Changed);
    }
    let [level, kind] = read(&mut src)?;
    if kind != 1 {
        return Err(Error::Unsupported);
    }
    let mut desc = vec![0; u16::from_le_bytes(read(&mut src)?) as usize];
    src.read_exact(&mut desc)?;
    if read::<1>(&mut src)? != [1] {
        return Err(Error::Changed);
    }
    let name = String::from_utf8(field(&mut src)?).map_err(|_| Error::Changed)?;
    let comment = field(&mut src)?;
    let journal = comment.ends_with(b"jDC\x01");
    if read::<1>(&mut src)? != [0] {
        return Err(Error::Changed);
    }
    let data = decode(src, &desc, level, p)?;
    let bytes = &data[1..];
    if journal && comment != format!("{} jDC\x01", bytes.len()).as_bytes() {
        return Err(Error::Changed);
    }
    match read::<1>(src)?[0] {
        253 if read::<20>(src)? == Sha1::digest(bytes).as_slice() => {}
        254 if !journal => {}
        _ => return Err(Error::Changed),
    }
    if read::<1>(src)? != [255] {
        return Err(Error::Unsupported);
    }
    Ok(Block {
        name,
        data,
        journal,
        packed: src.stream_position()? - start,
    })
}

pub(super) fn visit(
    file: File,
    p: &Progress,
    mode: &mut Mode<'_>,
    snapshot: Option<usize>,
) -> Result<()> {
    let mut src = BufReader::new(file);
    let mut current: Option<Member> = None;
    let mut total = 0u64;
    while !src.fill_buf()?.is_empty() {
        let part = block(&mut src, p)?;
        if part.journal {
            if current.is_some() {
                return Err(Error::Unsupported);
            }
            return journal::parse(part, &mut src, p, snapshot)?.emit(mode, p, snapshot);
        }
        if snapshot.is_some() {
            return Err(Error::Unsupported);
        }
        let name = part.name;
        if !name.is_empty() {
            if let Some(old) = current.take() {
                old.finish(mode)?;
            }
            let dir = name.ends_with('/');
            let name = portable(name.trim_end_matches('/'))?;
            let spool = if !dir && mode.wants(&name)? {
                Some(tempfile::tempfile()?)
            } else {
                None
            };
            current = Some(Member {
                entry: Entry {
                    name,
                    dir,
                    size: 0,
                    packed: None,
                    encrypted: false,
                },
                spool,
            });
        }
        let member = current.as_mut().ok_or(Error::Unsupported)?;
        let bytes = &part.data[1..];
        if member.entry.dir && !bytes.is_empty() {
            return Err(Error::Changed);
        }
        total += bytes.len() as u64;
        if total > MAX_BYTES {
            return Err(Error::Limit);
        }
        member.entry.size += bytes.len() as u64;
        if let Some(f) = &mut member.spool {
            f.write_all(bytes)?;
        }
    }
    current.ok_or(Error::Changed)?.finish(mode)
}
