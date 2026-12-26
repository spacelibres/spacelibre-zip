//! HA ASC: a 31,200-byte sliding window and adaptive arithmetic coding.
use super::{Error, Progress, Result};
const WINDOW: usize = 31200;
const MAX_RUN: usize = 786;
const HALF: u32 = 32768;
const QUARTER: u32 = 16384;

// Arithmetic coding uses inclusive 16-bit endpoints, MSB-first output.
struct Coder<'a> {
    lo: u32,
    hi: u32,
    code: u32,
    pending: usize,
    input: Option<&'a [u8]>,
    bits: usize,
    output: Vec<u8>,
}
impl<'a> Coder<'a> {
    fn new(input: Option<&'a [u8]>) -> Result<Self> {
        let mut c = Self {
            lo: 0,
            hi: 65535,
            code: 0,
            pending: 0,
            input,
            bits: 0,
            output: vec![],
        };
        if let Some(data) = input {
            if data.len() < 2 {
                return Err(Error::Changed);
            }
            c.code = u16::from_be_bytes([data[0], data[1]]) as u32;
            c.bits = 16;
        }
        Ok(c)
    }
    fn bit(&mut self, b: bool) {
        if self.bits.is_multiple_of(8) {
            self.output.push(0)
        }
        if b {
            self.output[self.bits / 8] |= 128 >> (self.bits % 8)
        }
        self.bits += 1;
    }
    fn emit(&mut self, b: bool) {
        self.bit(b);
        for _ in 0..self.pending {
            self.bit(!b);
        }
        self.pending = 0;
    }
    fn finish(mut self) -> Vec<u8> {
        self.pending += 1;
        self.emit(self.lo >= QUARTER);
        if self.output.len() < 2 {
            self.output.resize(2, 0)
        }
        self.output
    }
    fn target(&self, total: u32) -> u32 {
        ((self.code - self.lo + 1) * total - 1) / (self.hi - self.lo + 1)
    }
    fn span(&mut self, start: u32, freq: u32, total: u32) -> Result<()> {
        if freq == 0 || start + freq > total {
            return Err(Error::Changed);
        }
        let width = self.hi - self.lo + 1;
        self.hi = self.lo + width * (start + freq) / total - 1;
        self.lo += width * start / total;
        loop {
            let base = if self.hi < HALF {
                0
            } else if self.lo >= HALF {
                HALF
            } else if self.lo >= QUARTER && self.hi < 3 * QUARTER {
                QUARTER
            } else {
                break;
            };
            self.lo = (self.lo - base) * 2;
            self.hi = (self.hi - base) * 2 + 1;
            if let Some(data) = self.input {
                // The last partial word is zero-filled. Never extend corrupt
                // input with an unbounded stream of synthetic symbols.
                if self.bits >= data.len() * 8 + 16 {
                    return Err(Error::Changed);
                }
                let bit =
                    (data.get(self.bits / 8).copied().unwrap_or(0) >> (7 - self.bits % 8)) & 1;
                self.code = (self.code - base) * 2 + u32::from(bit);
                self.bits += 1;
            } else if base == QUARTER {
                self.pending += 1;
            } else {
                self.emit(base != 0)
            }
        }
        Ok(())
    }
    fn uniform(&mut self, value: usize, count: usize) -> Result<usize> {
        if count == 0 {
            return Err(Error::Changed);
        }
        let v = if self.input.is_some() {
            self.target(count as u32)
        } else {
            value as u32
        };
        self.span(v, 1, count as u32)?;
        Ok(v as usize)
    }
}

// A complete binary tree for cumulative frequency queries and updates.
struct Counts {
    n: usize,
    tree: Vec<u32>,
}
impl Counts {
    fn new(n: usize, initial: u32) -> Self {
        let mut f = Self {
            n,
            tree: vec![initial; 2 * n],
        };
        f.rebuild();
        f
    }
    fn rebuild(&mut self) {
        for i in (1..self.n).rev() {
            self.tree[i] = self.tree[i * 2] + self.tree[i * 2 + 1]
        }
    }
    fn get(&self, i: usize) -> u32 {
        self.tree[self.n + i]
    }
    fn total(&self) -> u32 {
        self.tree[1]
    }
    fn set(&mut self, i: usize, v: u32) {
        let mut j = self.n + i;
        self.tree[j] = v;
        while j > 1 {
            j /= 2;
            self.tree[j] = self.tree[2 * j] + self.tree[2 * j + 1];
        }
    }
    fn add(&mut self, i: usize, by: u32, limit: u32) {
        self.set(i, self.get(i) + by);
        if self.total() >= limit {
            for f in &mut self.tree[self.n..] {
                if *f > 1 {
                    *f /= 2
                }
            }
            self.rebuild();
        }
    }
    fn select(&self, c: &mut Coder, wanted: usize, total: u32) -> Result<usize> {
        let mut start = 0;
        let i = if c.input.is_some() {
            let t = c.target(total);
            let mut j = 1;
            while j < self.n {
                j *= 2;
                if t >= start + self.tree[j] {
                    start += self.tree[j];
                    j += 1;
                }
            }
            j - self.n
        } else {
            let mut j = self.n + wanted;
            while j > 1 {
                if j & 1 != 0 {
                    start += self.tree[j - 1]
                }
                j /= 2;
            }
            wanted
        };
        c.span(start, self.get(i), total)?;
        Ok(i)
    }
}

struct Adaptive {
    seen: Counts,
    novel: Counts,
    escape: u32,
    step: u32,
    limit: u32,
    radius: usize,
}
impl Adaptive {
    fn new(n: usize, step: u32, limit: u32, radius: usize) -> Self {
        Self {
            seen: Counts::new(n, 0),
            novel: Counts::new(n, 1),
            escape: step,
            step,
            limit,
            radius,
        }
    }
    fn symbol(&mut self, c: &mut Coder, wanted: usize) -> Result<usize> {
        let split = self.seen.total();
        let total = split + self.escape;
        let first = if c.input.is_some() {
            c.target(total) >= split
        } else {
            self.seen.get(wanted) == 0
        };
        let s = if first {
            c.span(split, self.escape, total)?;
            if self.novel.total() == 0 {
                return Err(Error::Changed);
            }
            let s = self.novel.select(c, wanted, self.novel.total())?;
            self.novel.set(s, 0);
            self.escape = if self.novel.total() == 0 {
                0
            } else {
                self.escape + self.step
            };
            for i in s.saturating_sub(self.radius)..(s + self.radius).min(self.novel.n - 1) {
                if self.novel.get(i) > 0 {
                    self.novel.add(i, 1, self.limit)
                }
            }
            s
        } else {
            self.seen.select(c, wanted, total)?
        };
        self.seen.add(s, self.step, self.limit);
        // On the third observation, subtract a full step and floor at one.
        if self.seen.get(s) == self.step * 3 {
            self.escape = self.escape.saturating_sub(self.step).max(1)
        }
        Ok(s)
    }
}

struct Model {
    types: [[u32; 2]; 4],
    context: usize,
    chars: Adaptive,
    lengths: Adaptive,
    distances: Counts,
    active: usize,
}
impl Model {
    fn new() -> Self {
        let mut distances = Counts::new(16, 0);
        distances.set(0, 24);
        Self {
            types: [[40; 2]; 4],
            context: 0,
            chars: Adaptive::new(256, 1, 1000, 8),
            lengths: Adaptive::new(64, 8, 6000, 4),
            distances,
            active: 1,
        }
    }
    // 0 literal, 1 match, 2 end.
    fn kind(&mut self, c: &mut Coder, wanted: usize) -> Result<usize> {
        let f = &mut self.types[self.context];
        let total = f[0] + f[1] + 1;
        let k = if c.input.is_some() {
            let t = c.target(total);
            if t < f[0] {
                0
            } else if t < total - 1 {
                1
            } else {
                2
            }
        } else {
            wanted
        };
        if k == 2 {
            c.span(total - 1, 1, total)?;
            return Ok(2);
        }
        c.span(if k == 0 { 0 } else { f[0] }, f[k], total)?;
        f[k] += 40;
        if total > 6000 {
            for v in f.iter_mut() {
                *v = (*v / 2).max(1)
            }
        }
        self.context = (self.context * 2 + k) % 4;
        Ok(k)
    }
    fn distance(&mut self, c: &mut Coder, pos: usize, wanted: usize) -> Result<usize> {
        let valid = pos.min(WINDOW);
        if valid == 0 {
            return Err(Error::Changed);
        }
        while valid > 1 << (self.active - 1) {
            self.distances.add(self.active, 24, 6000);
            self.active += 1;
        }
        let offset = wanted.saturating_sub(1);
        let s = usize::BITS - offset.leading_zeros();
        let i = self
            .distances
            .select(c, s as usize, self.distances.total())?;
        self.distances.add(i, 24, 6000);
        if i < 2 {
            return Ok(i + 1);
        }
        let base = 1 << (i - 1);
        let extra = c.uniform(offset.saturating_sub(base), base.min(valid - base))?;
        Ok(1 + base + extra)
    }
    fn length(&mut self, c: &mut Coder, wanted: usize) -> Result<usize> {
        let raw = wanted.saturating_sub(3);
        let code = match raw {
            0..=14 => raw,
            783 => 15,
            _ => 16 + (raw - 15) / 16,
        };
        Ok(match self.lengths.symbol(c, code)? {
            15 => MAX_RUN,
            n @ 0..=14 => 3 + n,
            n => 18 + (n - 16) * 16 + c.uniform(raw.saturating_sub(15) % 16, 16)?,
        })
    }
}

pub(super) fn decode(data: &[u8], size: usize, p: &Progress) -> Result<Vec<u8>> {
    let mut c = Coder::new(Some(data))?;
    let mut m = Model::new();
    let mut out = Vec::with_capacity(size.min(1 << 20));
    let mut next = 0;
    loop {
        let pos = out.len();
        if pos >= next {
            p.check()?;
            next = pos + 65536
        }
        match m.kind(&mut c, 0)? {
            2 => {
                return if pos == size {
                    Ok(out)
                } else {
                    Err(Error::Changed)
                };
            }
            0 if pos < size => out.push(m.chars.symbol(&mut c, 0)? as u8),
            1 => {
                let d = m.distance(&mut c, pos, 0)?;
                let len = m.length(&mut c, 0)?;
                if d > pos || len > size - pos {
                    return Err(Error::Changed);
                }
                for i in pos..pos + len {
                    out.push(out[i - d])
                }
            }
            _ => return Err(Error::Changed),
        }
    }
}

fn hash(data: &[u8], pos: usize) -> usize {
    (usize::from(data[pos]) * 251 * 251
        + usize::from(data[pos + 1]) * 251
        + usize::from(data[pos + 2]))
        & 65535
}

pub(super) fn encode(data: &[u8], depth: usize, p: &Progress) -> Result<Option<Vec<u8>>> {
    let mut c = Coder::new(None)?;
    let mut m = Model::new();
    let mut heads = vec![usize::MAX; 65536];
    let mut links = vec![usize::MAX; WINDOW];
    let mut pos = 0;
    let mut next = 0;
    while pos < data.len() {
        if pos >= next {
            p.check()?;
            next = pos + 65536;
            if c.output.len() >= data.len() {
                return Ok(None);
            }
        }
        let mut len = 1;
        let mut distance = 0;
        let max = (data.len() - pos).min(MAX_RUN);
        if max >= 3 {
            let mut j = heads[hash(data, pos)];
            for _ in 0..depth {
                if j >= pos || pos - j > WINDOW {
                    break;
                }
                if data[j + len] == data[pos + len] {
                    let mut n = 0;
                    while n < max && data[j + n] == data[pos + n] {
                        n += 1
                    }
                    if n >= 3 && n > len {
                        len = n;
                        distance = pos - j;
                    }
                    if n == max {
                        break;
                    }
                }
                j = links[j % WINDOW];
            }
        }
        if len == 1 {
            m.kind(&mut c, 0)?;
            m.chars.symbol(&mut c, usize::from(data[pos]))?;
        } else {
            m.kind(&mut c, 1)?;
            m.distance(&mut c, pos, distance)?;
            m.length(&mut c, len)?;
        }
        for i in pos..(pos + len).min(data.len().saturating_sub(2)) {
            let h = hash(data, i);
            links[i % WINDOW] = heads[h];
            heads[h] = i;
        }
        pos += len;
    }
    m.kind(&mut c, 2)?;
    let bytes = c.finish();
    Ok((bytes.len() < data.len()).then_some(bytes))
}
