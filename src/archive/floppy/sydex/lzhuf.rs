//! TeleDisk 2.x LZHUF. The outer header is uncompressed; no byte count
//! precedes the bitstream. Stop exactly where the track parser finishes.
use super::*;

const SYMBOLS: usize = 314;
const ROOT: usize = 2 * SYMBOLS - 2;
const LEAF: usize = ROOT + 1;
const WINDOW: usize = 4096;
const MAX_MATCH: usize = 60;
const LIMIT: usize = 4 << 20;

#[derive(Copy, Clone, Default)]
struct Node {
    weight: u16,
    // Index of first sibling, or LEAF + literal/length.
    child: usize,
}
struct Model {
    nodes: Vec<Node>,
    up: Vec<usize>,
}
impl Model {
    fn new() -> Self {
        let mut model = Self {
            nodes: (0..SYMBOLS)
                .map(|s| Node {
                    weight: 1,
                    child: LEAF + s,
                })
                .collect(),
            up: vec![0; LEAF + SYMBOLS],
        };
        model.merge();
        model
    }
    fn merge(&mut self) {
        // Preserve the order of equal weights. Each pair of adjacent nodes
        // becomes the next internal node in the sorted queue.
        for child in (0..ROOT).step_by(2) {
            let weight = self.nodes[child].weight + self.nodes[child + 1].weight;
            let slot = self.nodes.partition_point(|n| n.weight <= weight);
            self.nodes.insert(slot, Node { weight, child });
        }
        for slot in 0..=ROOT {
            self.relink(slot);
        }
    }
    fn relink(&mut self, slot: usize) {
        let n = self.nodes[slot].child;
        self.up[n] = slot;
        if n < LEAF {
            self.up[n + 1] = slot;
        }
    }
    fn observe(&mut self, symbol: usize) {
        if self.nodes[ROOT].weight == 32768 {
            self.nodes.retain_mut(|n| {
                n.weight = n.weight.div_ceil(2);
                n.child >= LEAF
            });
            self.merge();
        }
        let mut slot = self.up[LEAF + symbol];
        loop {
            let w = self.nodes[slot].weight;
            let mut last = slot;
            while last < ROOT && self.nodes[last + 1].weight == w {
                last += 1;
            }
            if slot != last {
                self.nodes.swap(slot, last);
                self.relink(slot);
                self.relink(last);
            }
            self.nodes[last].weight += 1;
            if last == ROOT {
                break;
            }
            slot = self.up[last];
        }
    }
    fn write(&mut self, symbol: usize, dst: &mut Bits) {
        let mut path = 0u64;
        let mut slot = self.up[LEAF + symbol];
        let mut depth = 0;
        while slot != ROOT {
            path = (path << 1) | (slot & 1) as u64;
            depth += 1;
            slot = self.up[slot];
        }
        for _ in 0..depth {
            dst.put((path & 1) as usize, 1);
            path >>= 1;
        }
        self.observe(symbol);
    }
}

// Canonical distance codes. Start value, first prefix, prefix width.
const GROUPS: [(usize, usize, usize); 6] = [
    (0, 0, 3),
    (1, 2, 4),
    (4, 10, 5),
    (12, 36, 6),
    (24, 96, 7),
    (48, 240, 8),
];
#[derive(Default)]
struct Bits {
    data: Vec<u8>,
    used: usize,
}
impl Bits {
    fn put(&mut self, value: usize, width: usize) {
        for i in (0..width).rev() {
            if self.used == 0 {
                self.data.push(0);
            }
            *self.data.last_mut().unwrap() |= (((value >> i) & 1) as u8) << (7 - self.used);
            self.used = (self.used + 1) % 8;
        }
    }
    fn distance(&mut self, distance: usize) {
        let n = distance - 1;
        let high = n >> 6;
        let (start, code, width) = GROUPS.iter().rev().copied().find(|g| high >= g.0).unwrap();
        self.put(code + high - start, width);
        self.put(n & 63, 6);
    }
}

pub(super) fn encode(data: &[u8], p: &Progress) -> Result<Vec<u8>> {
    let mut dst = Bits::default();
    let mut model = Model::new();
    // Bounded hash chains. Positions are stored as offsets plus one.
    let mut heads = vec![0; 65536];
    let mut links = vec![0; WINDOW];
    let hash = |pos: usize| {
        let key = (usize::from(data[pos]) << 16)
            | (usize::from(data[pos + 1]) << 8)
            | usize::from(data[pos + 2]);
        (key.wrapping_mul(0x9e3779b1) >> 16) & 65535
    };
    let mut pos = 0;
    while pos < data.len() {
        p.check()?;
        let end = (data.len() - pos).min(MAX_MATCH);
        let mut len = 1;
        let mut dist = 0;
        if end >= 3 {
            let mut prev = heads[hash(pos)];
            for _ in 0..64 {
                if prev == 0 || prev <= pos.saturating_sub(WINDOW) {
                    break;
                }
                let at = prev - 1;
                if data[at + len] == data[pos + len] {
                    let mut n = 0;
                    while n < end && data[at + n] == data[pos + n] {
                        n += 1;
                    }
                    if n >= 3 && n > len {
                        len = n;
                        dist = pos - at;
                        if len == end {
                            break;
                        }
                    }
                }
                prev = links[at % WINDOW];
            }
        }
        if len == 1 {
            model.write(data[pos] as usize, &mut dst);
        } else {
            model.write(253 + len, &mut dst);
            dst.distance(dist);
        }
        for at in pos..(pos + len).min(data.len().saturating_sub(2)) {
            let key = hash(at);
            links[at % WINDOW] = heads[key];
            heads[key] = at + 1;
        }
        pos += len;
    }
    Ok(dst.data)
}

struct Decoder<'a> {
    src: &'a [u8],
    bit: usize,
    model: Model,
    bytes: Vec<u8>,
    read: usize,
}
impl Decoder<'_> {
    fn bits(&mut self, count: usize) -> Result<usize> {
        let mut n = 0;
        for _ in 0..count {
            let b = self.src.get(self.bit / 8).ok_or(Error::Changed)?;
            n = (n << 1) | usize::from((b >> (7 - self.bit % 8)) & 1);
            self.bit += 1;
        }
        Ok(n)
    }
    fn distance(&mut self) -> Result<usize> {
        let mut prefix = self.bits(2)?;
        for (i, (start, code, _)) in GROUPS.iter().copied().enumerate() {
            prefix = (prefix << 1) | self.bits(1)?;
            let high = start + prefix - code;
            let next = GROUPS.get(i + 1).map_or(64, |g| g.0);
            if high < next {
                return Ok(1 + (high << 6) + self.bits(6)?);
            }
        }
        Err(Error::Changed)
    }
    fn step(&mut self) -> Result<()> {
        let mut index = ROOT;
        loop {
            let child = self.model.nodes[index].child;
            if child >= LEAF {
                let s = child - LEAF;
                self.model.observe(s);
                if s < 256 {
                    self.bytes.push(s as u8);
                } else {
                    let dist = self.distance()?;
                    for _ in 0..s - 253 {
                        let byte = if dist > self.bytes.len() {
                            b' '
                        } else {
                            self.bytes[self.bytes.len() - dist]
                        };
                        self.bytes.push(byte);
                    }
                }
                return Ok(());
            }
            index = child + self.bits(1)?;
        }
    }
}

// The sector parser drives both readers. A malformed stream cannot cause
// expansion past the requested records, plus at most one partial match.
pub(super) struct Body<'a> {
    plain: &'a [u8],
    packed: Option<Decoder<'a>>,
}
impl<'a> Body<'a> {
    pub(super) fn new(src: &'a [u8], compressed: bool) -> Self {
        Self {
            plain: src,
            packed: compressed.then(|| Decoder {
                src,
                bit: 0,
                model: Model::new(),
                bytes: Vec::new(),
                read: 0,
            }),
        }
    }
    pub(super) fn take(&mut self, len: usize) -> Result<&[u8]> {
        let Some(d) = &mut self.packed else {
            return take(&mut self.plain, len);
        };
        let start = d.read;
        let end = start
            .checked_add(len)
            .filter(|n| *n <= LIMIT)
            .ok_or(Error::Limit)?;
        while d.bytes.len() < end {
            d.step()?;
        }
        d.read = end;
        Ok(&d.bytes[start..end])
    }
    pub(super) fn finished(&self) -> bool {
        let Some(d) = &self.packed else {
            return self.plain.is_empty();
        };
        let unused = d.src.len() * 8 - d.bit;
        d.read == d.bytes.len()
            && unused < 8
            && (unused == 0 || d.src.last().is_some_and(|b| b & ((1 << unused) - 1) == 0))
    }
}

#[test]
fn all_distances_bounds_and_cancellation() {
    let mut bits = Bits::default();
    for d in 1..=WINDOW {
        bits.distance(d);
    }
    let mut reader = Body::new(&bits.data, true);
    for d in 1..=WINDOW {
        assert_eq!(reader.packed.as_mut().unwrap().distance().unwrap(), d);
    }
    assert!(reader.finished());
    assert!(matches!(reader.take(LIMIT + 1), Err(Error::Limit)));
    let p = Progress::default();
    p.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(matches!(encode(b"cancel", &p), Err(Error::Cancelled)));
    let mut short = Body::new(&[0], true);
    assert!(short.take(100).is_err());
}
