//! Hyper HP uses a list of phrases. A reference to entry j joins entries
//! j-1 and j. A reference to the current entry doubles its predecessor.
use super::*;
#[cfg(test)]
mod tests;
mod tree;
use tree::Tree;

const START: usize = 255;
const FULL: usize = 8191;

#[derive(Default)]
struct Output {
    bits: dos::Bits,
    bytes: Vec<u8>,
}
impl Output {
    fn put(&mut self, v: u16, n: u8) -> Result<()> {
        self.bits.put(&mut self.bytes, v, n)?;
        Ok(())
    }
}
struct Input<'a> {
    data: &'a [u8],
    at: usize,
}
impl Input<'_> {
    fn get(&mut self, n: usize) -> Result<usize> {
        if self.at + n > self.data.len() * 8 {
            return Err(Error::Changed);
        }
        let mut value = 0;
        for i in 0..n {
            value |= usize::from((self.data[self.at / 8] >> (self.at % 8)) & 1) << i;
            self.at += 1;
        }
        Ok(value)
    }
}

struct Model {
    tree: Tree,
    local: usize,
    span: usize,
    base: usize,
    // Positions are promoted through three frequency classes, then get
    // their own Huffman symbol. Store both permutations for cheap encoding.
    positions: Vec<usize>,
    rank: Vec<usize>,
    boundary: [usize; 4],
}
impl Model {
    fn new(count: usize, version: u8) -> Result<Self> {
        let (local, span) = if version >> 4 == 3 {
            (10, 75)
        } else {
            (8, 2 + (78 * (count - START)) / 7936)
        };
        let base = local + span + 1;
        Ok(Self {
            tree: Tree::new(base + 3)?,
            local,
            span,
            base,
            positions: (0..=count).collect(),
            rank: (0..=count).collect(),
            boundary: [START, 0, 0, 0],
        })
    }

    fn promote(&mut self, group: usize, rank: usize) -> Result<usize> {
        let front = self.boundary[group + 1];
        let end = self.boundary[group];
        if rank < front || rank > end || (group > 0 && rank == end) {
            return Err(Error::Changed);
        }
        let value = self.positions[rank];
        self.rank[value] = front;
        self.rank[self.positions[front]] = rank;
        self.positions.swap(front, rank);
        self.boundary[group + 1] += 1;
        if group == 2 {
            self.tree.promote()?;
        }
        Ok(value)
    }

    fn read(&mut self, at: usize, input: &mut Input<'_>) -> Result<usize> {
        self.boundary[0] = START.max(at - self.span);
        let symbol = self.tree.symbol(input)?;
        if symbol < self.base {
            return Ok(symbol);
        }
        let index = symbol - self.base;
        let value = if index < 3 {
            let start = self.boundary[index + 1];
            let limit = self.boundary[index] - start;
            let mut offset = 0;
            for n in 0..14 {
                offset |= input.get(1)? << n;
                if (2 << n) + offset > limit {
                    break;
                }
            }
            self.promote(index, start + offset)?
        } else {
            *self.positions.get(index - 3).ok_or(Error::Changed)?
        };
        // Return literal and absolute codes in a range above the controls.
        Ok(self.base + value)
    }

    fn emit(&mut self, at: usize, value: usize, out: &mut Output) -> Result<()> {
        if value >= 256 && at - value <= self.span {
            return self.tree.emit(self.local + at - value, out);
        }
        self.boundary[0] = START.max(at - self.span);
        let rank = self.rank[value];
        if rank < self.boundary[3] {
            return self.tree.emit(self.base + 3 + rank, out);
        }
        let group = if rank < self.boundary[2] {
            2
        } else if rank < self.boundary[1] {
            1
        } else {
            0
        };
        self.tree.emit(self.base + group, out)?;
        let start = self.boundary[group + 1];
        let limit = self.boundary[group] - start;
        let offset = rank - start;
        for bits in 1..=14 {
            let low = offset & ((1 << bits) - 1);
            if (1 << bits) + low > limit {
                if low != offset {
                    return Err(Error::Changed);
                }
                out.put(low as u16, bits)?;
                break;
            }
        }
        self.promote(group, rank)?;
        Ok(())
    }
}

fn hash(src: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([src[at], src[at + 1]]))
}

pub(super) fn encode(src: &[u8], p: &Progress) -> Result<Vec<u8>> {
    let mut out = Output::default();
    let mut recent = vec![usize::MAX; 65536];
    let mut cursor = 0;
    let mut tokens = Vec::with_capacity(FULL - START);
    let mut starts = Vec::with_capacity(FULL - START + 1);
    while cursor < src.len() {
        recent.fill(usize::MAX);
        tokens.clear();
        starts.clear();
        starts.push(cursor);
        // Leave one free slot so the next block starts with a fresh table.
        while cursor < src.len() && START + tokens.len() < FULL - 1 {
            if tokens.len().is_multiple_of(512) {
                p.check()?;
            }
            let j = tokens.len();
            let mut best = 1;
            let mut value = src[cursor] as usize;
            if j != 0 {
                let prev = starts[j - 1];
                let n = cursor - prev;
                if n <= 2048
                    && cursor + 2 * n <= src.len()
                    && src[prev..cursor] == src[cursor..cursor + n]
                    && src[prev..cursor] == src[cursor + n..cursor + 2 * n]
                {
                    best = 2 * n;
                    value = START + j;
                }
            }
            if cursor + 1 < src.len() {
                let pair = recent[hash(src, cursor)];
                if pair != usize::MAX {
                    let a = starts[pair - 1];
                    let b = starts[pair + 1];
                    if b - a > best
                        && cursor + (b - a) <= src.len()
                        && src[a..b] == src[cursor..cursor + (b - a)]
                    {
                        best = b - a;
                        value = START + pair;
                    }
                }
            }
            tokens.push(value);
            cursor += best;
            starts.push(cursor);
            // A doubling code is itself a pair, not a new right half.
            if j > 0 && value != START + j && cursor - starts[j - 1] <= 4096 {
                recent[hash(src, starts[j - 1])] = j;
            }
        }
        let count = START + tokens.len();
        out.put(count as u16, 13)?;
        let mut model = Model::new(count, 0x25)?;
        for (i, &value) in tokens.iter().enumerate() {
            model.emit(START + i, value, &mut out)?;
        }
        if out.bytes.len() >= src.len() {
            return Ok(Vec::new());
        }
    }
    out.put(START as u16, 13)?;
    out.bits.finish(&mut out.bytes)?;
    Ok(out.bytes)
}
#[derive(Clone, Copy, Default)]
struct Phrase {
    value: usize,
    start: usize,
    end: usize,
}

// Hyper retains at least 1350 recently used phrases across a full table,
// together with their dependencies. Keep ranges in the already decoded
// output instead of recursively expanding pairs or following cyclic links.
fn compact(table: &mut [Phrase]) -> Result<usize> {
    let mut keep = vec![false; FULL];
    let mut count = 0;
    let mut pending = Vec::new();
    for at in (START..FULL).rev() {
        pending.push(at);
        while let Some(i) = pending.pop() {
            if keep[i] {
                continue;
            }
            keep[i] = true;
            count += 1;
            let value = table[i].value;
            if value >= 256 {
                pending.push(value - 1);
                if value != i {
                    pending.push(value);
                }
            }
        }
        if count >= 1350 {
            break;
        }
    }
    let mut map = vec![0; FULL];
    let mut next = START;
    for i in START..FULL {
        if !keep[i] {
            continue;
        }
        map[i] = next;
        let mut entry = table[i];
        if entry.value >= 256 {
            entry.value = map[entry.value];
            if entry.value < 256 {
                return Err(Error::Changed);
            }
        }
        table[next] = entry;
        next += 1;
    }
    Ok(next)
}

fn append(
    table: &mut [Phrase],
    at: usize,
    value: usize,
    out: &mut Vec<u8>,
    size: usize,
) -> Result<()> {
    let start = out.len();
    if start >= size {
        return Err(Error::Changed);
    }
    if value < 256 {
        out.push(value as u8);
    } else {
        if value > at {
            return Err(Error::Changed);
        }
        for i in [
            value - 1,
            if value == at || table[value].value == value {
                value - 1
            } else {
                value
            },
        ] {
            let prior = table[i];
            if prior.end <= prior.start
                || prior.end > start
                || prior.end - prior.start > size - out.len()
            {
                return Err(Error::Changed);
            }
            out.extend_from_within(prior.start..prior.end);
        }
    }
    table[at] = Phrase {
        value,
        start,
        end: out.len(),
    };
    Ok(())
}

pub(super) fn decode(data: &[u8], version: u8, size: usize, p: &Progress) -> Result<Vec<u8>> {
    let mut input = Input { data, at: 0 };
    let mut table = vec![Phrase::default(); FULL];
    let mut out = Vec::new();
    let mut start = START;
    while out.len() < size {
        p.check()?;
        let end = input.get(13)?;
        if end <= start {
            return Err(Error::Changed);
        }
        let mut model = Model::new(end, version)?;
        let mut last = 256;
        let mut at = start;
        while at < end {
            if at.is_multiple_of(512) {
                p.check()?;
            }
            let sym = model.read(at, &mut input)?;
            if sym == 0 {
                for _ in 0..2 {
                    last += 2;
                    if at >= end {
                        return Err(Error::Changed);
                    }
                    append(&mut table, at, last, &mut out, size)?;
                    at += 1;
                }
                while input.get(1)? != 0 {
                    last += 2;
                    if at >= end {
                        return Err(Error::Changed);
                    }
                    append(&mut table, at, last, &mut out, size)?;
                    at += 1;
                }
                continue;
            }
            let value = if sym < model.local {
                let pos = last + sym - if version >> 4 == 3 { 5 } else { 3 };
                if pos < 256 {
                    return Err(Error::Changed);
                }
                pos
            } else if sym < model.base {
                let pos = at - (sym - model.local);
                if pos < 256 {
                    return Err(Error::Changed);
                }
                pos
            } else {
                sym - model.base
            };
            if value >= 256 {
                last = value;
            }
            append(&mut table, at, value, &mut out, size)?;
            at += 1;
        }
        start = if end == FULL && out.len() < size {
            compact(&mut table)?
        } else {
            START
        };
    }
    if input.get(13)? != START {
        return Err(Error::Changed);
    }
    let pad = data.len() * 8 - input.at;
    if pad > 7 || input.get(pad)? != 0 {
        return Err(Error::Changed);
    }
    Ok(out)
}
