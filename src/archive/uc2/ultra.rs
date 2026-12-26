//! UC2 Ultra. Fields are MSB first within little-endian 16-bit words.
use super::*;

const LD: usize = 316;
const COUNT: usize = LD + 28;
const LENGTHS: [usize; 28] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 21, 23, 25, 27, 35, 43, 51, 59, 67, 75, 83, 91,
    155, 667, 2715,
];

fn len_bits(slot: usize) -> u8 {
    [0, 1, 3, 6, 9, 11, 15][if slot < 24 { slot / 8 } else { slot - 21 }]
}

fn defaults() -> [u8; COUNT] {
    std::array::from_fn(|i| match i {
        10 | 12 | 32 | 46 | 58 | 92 | 272..=283 => 7,
        0..=31 | 290..=299 => 9,
        33..=127 | 284..=289 => 8,
        256..=271 => 6,
        316..=324 => 4,
        325..=333 => 5,
        334..=343 => 6,
        _ => 10,
    })
}

// Build canonical codes in order of length then symbol. UC2 permits holes.
fn codes(lengths: &[u8], mut put: impl FnMut(usize, usize, u8)) -> Result<()> {
    let mut code = 0usize;
    for width in 1..=13 {
        code *= 2;
        for (sym, &len) in lengths.iter().enumerate() {
            if len == width {
                if code >= (1 << width) {
                    return Err(Error::Changed);
                }
                put(sym, code, width);
                code += 1;
            }
        }
    }
    Ok(())
}

struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}
impl Bits<'_> {
    fn get(&mut self, n: u8) -> Result<usize> {
        if self.at + n as usize > self.bytes.len() * 8 {
            return Err(Error::Changed);
        }
        let mut value = 0;
        for _ in 0..n {
            let b = self.bytes[(self.at / 8) ^ 1];
            value = (value << 1) | usize::from((b >> (7 - self.at % 8)) & 1);
            self.at += 1;
        }
        Ok(value)
    }
}

struct Tree {
    start: [usize; 14],
    ends: [usize; 14],
    symbols: Vec<usize>,
}
impl Tree {
    fn new(lens: &[u8]) -> Result<Self> {
        let mut tree = Self {
            start: [0; 14],
            ends: [0; 14],
            symbols: Vec::with_capacity(lens.len()),
        };
        codes(lens, |sym, c, n| {
            let i = n as usize;
            tree.start[i] = c - tree.symbols.len();
            tree.ends[i] = c + 1;
            tree.symbols.push(sym);
        })?;
        if tree.symbols.is_empty() {
            return Err(Error::Changed);
        }
        Ok(tree)
    }
    fn read(&self, b: &mut Bits<'_>) -> Result<usize> {
        let mut code = 0;
        for n in 1..=13 {
            code = code * 2 + b.get(1)?;
            if code < self.ends[n] {
                return Ok(self.symbols[code - self.start[n]]);
            }
        }
        Err(Error::Changed)
    }
}

// Delta symbols enumerate the previous length, its neighbours, then the
// remaining lengths. Zero has a special place in the sequence.
fn delta(prev: u8, code: usize) -> u8 {
    if prev == 0 {
        return ((14 - code) % 14) as u8;
    }
    let mut order = [0u8; 14];
    let mut i = 0;
    for distance in 0..=13 {
        let p = i32::from(prev);
        for v in [p - distance, p + distance] {
            if (1..=13).contains(&v) && (i == 0 || v != i32::from(order[i - 1])) {
                order[i] = v as u8;
                i += 1;
            }
        }
    }
    let zero = (2 * (14 - prev) as usize).min(13);
    order[zero..].rotate_right(1);
    order[code]
}

fn lengths(b: &mut Bits<'_>, history: &mut [u8; COUNT]) -> Result<()> {
    static DELTAS: std::sync::LazyLock<[[u8; 14]; 14]> = std::sync::LazyLock::new(|| {
        std::array::from_fn(|prev| std::array::from_fn(|sym| delta(prev as u8, sym)))
    });
    if b.get(1)? == 0 {
        *history = defaults();
        return Ok(());
    }
    let mask = b.get(2)?;
    let mut lens = [0; 15];
    for l in &mut lens {
        *l = b.get(3)? as u8;
    }
    let pre = Tree::new(&lens)?;
    let mut left = 0;
    let mut val = 0;
    for (i, len) in history.iter_mut().enumerate() {
        if (i < 32 && mask & 1 == 0 && !matches!(i, 9 | 10 | 12 | 13))
            || ((128..256).contains(&i) && mask & 2 == 0)
        {
            *len = 0;
            continue;
        }
        if left == 0 {
            match pre.read(b)? {
                14 => left = pre.read(b)? + 5,
                v => {
                    val = v;
                    left = 1;
                }
            }
        }
        left -= 1;
        *len = DELTAS[*len as usize][val];
    }
    Ok(())
}

pub(super) fn decode(data: &[u8], dict: &[u8], limit: usize, p: &Progress) -> Result<Vec<u8>> {
    if !data.len().is_multiple_of(2) || data.len() > LIMIT {
        return Err(Error::Changed);
    }
    let mut b = Bits { bytes: data, at: 0 };
    let mut history = defaults();
    let mut out = Vec::new();
    let mut next = 0;
    let mut blocks = 0;
    while b.get(1)? != 0 {
        blocks += 1;
        if blocks > 65536 {
            return Err(Error::Limit);
        }
        p.check()?;
        lengths(&mut b, &mut history)?;
        if history[315] == 0 {
            return Err(Error::Changed);
        }
        let dist = Tree::new(&history[..LD])?;
        let len = Tree::new(&history[LD..])?;
        loop {
            if out.len() >= next {
                p.check()?;
                next = out.len() + 16384;
            }
            let sym = dist.read(&mut b)?;
            if sym < 256 {
                if out.len() == limit {
                    return Err(Error::Limit);
                }
                out.push(sym as u8);
                continue;
            }
            let slot = sym - 256;
            let bits = (slot / 15 * 4) as u8;
            let d = ((slot % 15 + 1) << bits) + b.get(bits)?;
            let l = len.read(&mut b)?;
            if d == 64001 {
                break;
            }
            let n = LENGTHS[l] + b.get(len_bits(l))?;
            if d > dict.len() + out.len() || n > limit - out.len() {
                return Err(Error::Changed);
            }
            for _ in 0..n {
                let from = dict.len() + out.len() - d;
                let byte = if from < dict.len() {
                    dict[from]
                } else {
                    out[from - dict.len()]
                };
                out.push(byte);
            }
        }
    }
    Ok(out)
}

#[derive(Default)]
struct Encoder {
    bytes: Vec<u8>,
    word: u32,
    used: u8,
    table: Vec<(usize, u8)>,
}
impl Encoder {
    fn start() -> Result<Self> {
        let lens = defaults();
        let mut enc = Self {
            table: vec![(0, 0); COUNT],
            ..Default::default()
        };
        codes(&lens[..LD], |s, c, n| enc.table[s] = (c, n))?;
        codes(&lens[LD..], |s, c, n| enc.table[s + LD] = (c, n))?;
        enc.bits(2, 2);
        Ok(enc)
    }
    fn bits(&mut self, v: usize, n: u8) {
        self.word = (self.word << n) | v as u32;
        self.used += n;
        if self.used >= 16 {
            self.used -= 16;
            self.bytes
                .extend(((self.word >> self.used) as u16).to_le_bytes());
        }
    }
    fn symbol(&mut self, i: usize) {
        let (v, n) = self.table[i];
        self.bits(v, n);
    }
    fn pair(&mut self, d: usize, n: usize) {
        let shift = match d {
            1..=15 => 0,
            16..=255 => 4,
            256..=4095 => 8,
            _ => 12,
        };
        self.symbol(255 + 15 * shift / 4 + (d >> shift));
        self.bits(d & ((1 << shift) - 1), shift as u8);
        let l = LENGTHS.partition_point(|&base| base <= n) - 1;
        self.symbol(LD + l);
        self.bits(n - LENGTHS[l], len_bits(l));
    }
    fn finish(mut self) -> Vec<u8> {
        self.pair(64001, 3);
        self.bits(0, 16 - self.used);
        self.bytes
    }
}

pub(super) fn dictionary_stream() -> Result<Vec<u8>> {
    let mut enc = Encoder::start()?;
    for _ in 0..2 {
        enc.pair(49152, 24576);
    }
    Ok(enc.finish())
}

// One most recent match per 3-byte hash. Search cost stays linear even on
// highly repetitive files, with a fixed-size table independent of input size.
pub(super) fn encode(src: &[u8], p: &Progress) -> Result<Vec<u8>> {
    if src.is_empty() {
        return Ok(vec![0, 0]);
    }
    let mut enc = Encoder::start()?;
    let mut recent = vec![usize::MAX; 65536];
    let mut i = 0;
    let mut next = 0;
    while i < src.len() {
        if i >= next {
            p.check()?;
            next = i + 16384;
        }
        if i + 3 <= src.len() {
            let key = u32::from_le_bytes([src[i], src[i + 1], src[i + 2], 0])
                .wrapping_mul(2654435761)
                >> 16;
            let old = std::mem::replace(&mut recent[key as usize], i);
            if old < i && i - old <= 64000 {
                let mut n = 0;
                let cap = (src.len() - i).min(32760);
                while n < cap && src[i + n] == src[old + n] {
                    n += 1;
                }
                if n >= 4 || n == 3 && i - old < 256 {
                    enc.pair(i - old, n);
                    i += n;
                    continue;
                }
            }
        }
        enc.symbol(src[i] as usize);
        i += 1;
    }
    Ok(enc.finish())
}
