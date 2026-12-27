//! LH1/LZHUF streams shared by DOS ICE and compressed TeleDisk 2.x.
//! The enclosing format supplies the uncompressed length or record sizes.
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
pub(super) struct Model {
    nodes: Vec<Node>,
    up: Vec<usize>,
}
impl Model {
    pub(super) fn new() -> Self {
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
    pub(super) fn write(&mut self, symbol: usize, dst: &mut Bits) {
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
pub(super) struct Bits {
    pub(super) data: Vec<u8>,
    used: usize,
}
impl Bits {
    pub(super) fn put(&mut self, value: usize, width: usize) {
        for i in (0..width).rev() {
            if self.used == 0 {
                self.data.push(0);
            }
            *self.data.last_mut().unwrap() |= (((value >> i) & 1) as u8) << (7 - self.used);
            self.used = (self.used + 1) % 8;
        }
    }
    pub(super) fn prefix(&mut self, high: usize) {
        debug_assert!(high < 64);
        let (start, code, width) = GROUPS.iter().rev().copied().find(|g| high >= g.0).unwrap();
        self.put(code + high - start, width);
    }
    fn distance(&mut self, distance: usize) {
        let n = distance - 1;
        self.prefix(n >> 6);
        self.put(n & 63, 6);
    }
}

pub(super) fn encode(data: &[u8], p: &Progress) -> Result<Vec<u8>> {
    let mut output = Vec::new();
    encode_stream(data, data.len(), &mut output, p)?;
    Ok(output)
}

pub(super) fn encode_stream(
    mut input: impl Read,
    size: usize,
    output: &mut impl Write,
    p: &Progress,
) -> Result<()> {
    let mut dst = Bits::default();
    let mut model = Model::new();
    let mut heads = vec![0usize; 65536];
    let mut links = vec![0usize; WINDOW];
    // Retain enough lookahead for both a complete match and the last
    // 3-byte hash inserted by that match. Hash links are absolute offsets.
    const CHUNK: usize = 65536;
    let mut buf = vec![0u8; WINDOW + CHUNK + MAX_MATCH + 2];
    let mut base = 0;
    let mut filled = 0;
    let mut pos = 0;
    while pos < size {
        p.check()?;
        let next = pos.saturating_sub(WINDOW);
        buf.copy_within(next - base..filled - base, 0);
        base = next;
        let stop = (pos + CHUNK).min(size);
        let end = (base + buf.len()).min(size);
        input.read_exact(&mut buf[filled - base..end - base])?;
        filled = end;
        let hash = |at: usize| {
            let k = at - base;
            let key = (usize::from(buf[k]) << 16)
                | (usize::from(buf[k + 1]) << 8)
                | usize::from(buf[k + 2]);
            (key.wrapping_mul(0x9e3779b1) >> 16) & 65535
        };
        while pos < stop {
            let max = (size - pos).min(MAX_MATCH);
            let mut len = 1;
            let mut dist = 0;
            if max >= 3 {
                let mut prev = heads[hash(pos)];
                for _ in 0..64 {
                    if prev <= pos.saturating_sub(WINDOW) {
                        break;
                    }
                    let at = prev - 1;
                    if buf[at - base + len] == buf[pos - base + len] {
                        let mut n = 0;
                        while n < max && buf[at - base + n] == buf[pos - base + n] {
                            n += 1;
                        }
                        if n >= 3 && n > len {
                            len = n;
                            dist = pos - at;
                            if len == max {
                                break;
                            }
                        }
                    }
                    prev = links[at % WINDOW];
                }
            }
            if len == 1 {
                model.write(buf[pos - base] as usize, &mut dst);
            } else {
                model.write(253 + len, &mut dst);
                dst.distance(dist);
            }
            for at in pos..(pos + len).min(size.saturating_sub(2)) {
                let key = hash(at);
                links[at % WINDOW] = heads[key];
                heads[key] = at + 1;
            }
            pos += len;
        }
        // The next chunk continues in the same partially filled byte.
        let used = dst.data.len() - usize::from(dst.used != 0);
        output.write_all(&dst.data[..used])?;
        dst.data.drain(..used);
    }
    if input.read(&mut [0])? != 0 {
        return Err(Error::Changed);
    }
    output.write_all(&dst.data)?;
    Ok(())
}

pub(super) struct Decoder<R> {
    src: R,
    byte: u8,
    left: u8,
    model: Model,
    ring: [u8; WINDOW],
    pos: usize,
    pending: usize,
    distance: usize,
}
impl<R: Read> Decoder<R> {
    pub(super) fn new(src: R) -> Self {
        Self {
            src,
            byte: 0,
            left: 0,
            model: Model::new(),
            ring: [b' '; WINDOW],
            pos: 0,
            pending: 0,
            distance: 0,
        }
    }
    fn bits(&mut self, count: usize) -> Result<usize> {
        let mut n = 0;
        for _ in 0..count {
            if self.left == 0 {
                self.src.read_exact(std::slice::from_mut(&mut self.byte))?;
                self.left = 8;
            }
            n = (n << 1) | usize::from(self.byte >> 7);
            self.byte <<= 1;
            self.left -= 1;
        }
        Ok(n)
    }
    fn distance(&mut self) -> Result<usize> {
        let mut prefix = self.bits(2)?;
        for (i, (start, code, _)) in GROUPS.iter().copied().enumerate() {
            prefix = (prefix << 1) | self.bits(1)?;
            let high = start + prefix - code;
            if high < GROUPS.get(i + 1).map_or(64, |g| g.0) {
                return Ok(1 + (high << 6) + self.bits(6)?);
            }
        }
        Err(Error::Changed)
    }
    fn next(&mut self) -> Result<u8> {
        if self.pending == 0 {
            let mut index = ROOT;
            loop {
                let child = self.model.nodes[index].child;
                if child >= LEAF {
                    let s = child - LEAF;
                    self.model.observe(s);
                    if s < 256 {
                        return Ok(s as u8);
                    }
                    self.distance = self.distance()?;
                    self.pending = s - 253;
                    break;
                }
                index = child + self.bits(1)?;
            }
        }
        self.pending -= 1;
        Ok(self.ring[(self.pos + WINDOW - self.distance) % WINDOW])
    }
    pub(super) fn fill(&mut self, output: &mut [u8]) -> Result<()> {
        for b in output {
            *b = self.next()?;
            self.ring[self.pos] = *b;
            self.pos = (self.pos + 1) % WINDOW;
        }
        Ok(())
    }
    pub(super) fn finished(&self) -> bool {
        self.pending == 0 && self.byte == 0
    }
    pub(super) fn source(&self) -> &R {
        &self.src
    }
}

// TD0 uses a record terminator instead of a byte count. Keep its own
// expansion quota separate from the ICE framing limits.
pub(super) struct Body<'a> {
    plain: &'a [u8],
    packed: Option<Decoder<&'a [u8]>>,
    scratch: Vec<u8>,
    remaining: usize,
}
impl<'a> Body<'a> {
    pub(super) fn new(src: &'a [u8], compressed: bool) -> Self {
        Self {
            plain: src,
            packed: compressed.then(|| Decoder::new(src)),
            scratch: Vec::new(),
            remaining: LIMIT,
        }
    }
    pub(super) fn take(&mut self, len: usize) -> Result<&[u8]> {
        let Some(d) = &mut self.packed else {
            return self.plain.split_off(..len).ok_or(Error::Changed);
        };
        self.remaining = self.remaining.checked_sub(len).ok_or(Error::Limit)?;
        self.scratch.resize(len, 0);
        d.fill(&mut self.scratch)?;
        Ok(&self.scratch)
    }
    pub(super) fn finished(&self) -> bool {
        self.packed.as_ref().map_or_else(
            || self.plain.is_empty(),
            |d| d.finished() && d.source().is_empty(),
        )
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
