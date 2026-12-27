//! ACE 1.0 LZ77. Bits are consumed from the high end of little-endian
//! 32-bit words. Every block has a main tree and a match-length tree.
use super::*;
use std::{cmp::Reverse, collections::BinaryHeap};

#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    word: u32,
    used: usize,
}
impl Bits {
    fn put(&mut self, value: usize, width: usize) {
        for i in (0..width).rev() {
            self.word = (self.word << 1) | ((value >> i) & 1) as u32;
            self.used += 1;
            if self.used == 32 {
                self.bytes.extend(self.word.to_le_bytes());
                self.used = 0;
                self.word = 0;
            }
        }
    }
    fn finish(mut self) -> Vec<u8> {
        if self.used != 0 {
            self.bytes
                .extend((self.word << (32 - self.used)).to_le_bytes());
        }
        self.bytes
    }
}

fn widths(freq: &[usize]) -> Vec<u8> {
    let n = freq.iter().rposition(|&f| f > 0).unwrap_or(0).max(1) + 1;
    let mut weights = freq[..n].to_vec();
    if weights.iter().filter(|&&w| w != 0).count() < 2 {
        weights[0] = weights[0].max(1);
        weights[1] = weights[1].max(1);
    }
    loop {
        let mut heap = BinaryHeap::new();
        let mut parent = vec![0; 2 * n];
        for (symbol, &weight) in weights.iter().enumerate() {
            if weight != 0 {
                heap.push(Reverse((weight, symbol)));
            }
        }
        let mut branch = n;
        while heap.len() > 1 {
            let Reverse((a, i)) = heap.pop().unwrap();
            let Reverse((b, j)) = heap.pop().unwrap();
            parent[i] = branch;
            parent[j] = branch;
            heap.push(Reverse((a + b, branch)));
            branch += 1;
        }
        let mut lens = vec![0u8; n];
        for (i, len) in lens.iter_mut().enumerate() {
            let mut k = i;
            while parent[k] != 0 {
                *len += 1;
                k = parent[k];
            }
        }
        if lens.iter().all(|&w| w <= 11) {
            return lens;
        }
        // Reduce skew without introducing symbols for unused positions.
        for weight in &mut weights {
            *weight = weight.div_ceil(2);
        }
    }
}

struct Book(Vec<(usize, usize)>);
impl Book {
    fn new(lens: &[u8]) -> Self {
        // The ACE wire order for equal lengths is defined by partition
        // swaps, including zero-width symbols. Stable sorting changes it.
        let mut order: Vec<_> = (0..lens.len()).collect();
        let mut ranges = vec![(0, order.len())];
        while let Some((lo, hi)) = ranges.pop() {
            if hi - lo <= 2 && lens.len() > 2 {
                if hi - lo == 2 && lens[order[lo]] < lens[order[lo + 1]] {
                    order.swap(lo, lo + 1);
                }
                continue;
            }
            let pivot = lens[order[hi - 1]];
            let (mut a, mut b) = (lo, hi);
            loop {
                while a < hi && lens[order[a]] > pivot {
                    a += 1;
                }
                while b > lo && lens[order[b - 1]] < pivot {
                    b -= 1;
                }
                if a < b {
                    b -= 1;
                    order.swap(a, b);
                    a += 1;
                }
                if a + 1 >= b {
                    break;
                }
            }
            // At an odd split the two inclusive partitions can share
            // their endpoint. ACE processes the left partition first.
            if hi > a + 1 {
                ranges.push((a, hi));
            }
            if b > lo + 1 {
                ranges.push((lo, b));
            }
        }
        let mut table = vec![(0, 0); lens.len()];
        let mut code = 0;
        let mut previous = 0;
        for i in order.into_iter().rev() {
            let width = lens[i] as usize;
            if width == 0 {
                continue;
            }
            code <<= width - previous;
            table[i] = (code, width);
            previous = width;
            code += 1;
        }
        Self(table)
    }
    fn symbol(&self, bits: &mut Bits, index: usize) {
        let (value, len) = self.0[index];
        debug_assert_ne!(len, 0);
        bits.put(value, len);
    }
    fn send(bits: &mut Bits, freq: &[usize]) -> Self {
        let lens = widths(freq);
        // 12 deltas modulo 12, plus a run of 4..19 repeated widths.
        // Three 3-bit and ten 4-bit codes form a complete secondary tree.
        let secondary = [3, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 3, 3];
        bits.put(lens.len() - 1, 9);
        bits.put(0, 4);
        bits.put(12, 4);
        for w in secondary {
            bits.put(w as usize, 3);
        }
        let meta = Self::new(&secondary);
        let mut last = 0;
        let mut i = 0;
        while i < lens.len() {
            let n = lens[i..]
                .iter()
                .take(19)
                .take_while(|&&w| w == last)
                .count();
            if n >= 4 {
                meta.symbol(bits, 12);
                bits.put(n - 4, 4);
                i += n;
            } else {
                meta.symbol(bits, ((12 + lens[i] - last) % 12) as usize);
                last = lens[i];
                i += 1;
            }
        }
        Self::new(&lens)
    }
}

struct Token {
    symbol: usize,
    offset: usize,
    length: usize,
}
fn block(src: &[u8], bits: &mut Bits, depth: usize) {
    let mut main = [0usize; 273];
    let mut lengths = [0usize; 255];
    let mut head = vec![u16::MAX; 4096];
    let mut prev = vec![u16::MAX; src.len()];
    for (i, b) in src.windows(3).enumerate() {
        let hash = (b[0] as usize * 251 + b[1] as usize * 17 + b[2] as usize) & 4095;
        prev[i] = std::mem::replace(&mut head[hash], i as u16);
    }
    let mut tokens = Vec::with_capacity(src.len());
    let mut i = 0;
    while i < src.len() {
        let limit = (src.len() - i).min(256);
        let (mut best, mut offset) = (0, 0);
        let mut j = prev[i] as usize;
        for _ in 0..depth {
            if j >= i || i - j > 4096 || best == limit {
                break;
            }
            let mut n = 0;
            while n < limit && src[j + n] == src[i + n] {
                n += 1;
            }
            if n > best {
                best = n;
                offset = i - j - 1;
            }
            j = prev[j] as usize;
        }
        let token = if best >= 3 {
            let length = best - if offset <= 255 { 2 } else { 3 };
            lengths[length] += 1;
            i += best;
            Token {
                symbol: 260 + (usize::BITS - offset.leading_zeros()) as usize,
                offset,
                length,
            }
        } else {
            i += 1;
            Token {
                symbol: src[i - 1] as usize,
                offset: 0,
                length: 0,
            }
        };
        main[token.symbol] += 1;
        tokens.push(token);
    }
    let symbols = Book::send(bits, &main);
    let sizes = Book::send(bits, &lengths);
    bits.put(tokens.len(), 15);
    for token in tokens {
        symbols.symbol(bits, token.symbol);
        if token.symbol >= 260 {
            bits.put(token.offset, token.symbol.saturating_sub(261));
            sizes.symbol(bits, token.length);
        }
    }
}

pub(super) fn compress(raw: &[u8], level: i64, p: &Progress) -> Result<Vec<u8>> {
    let depth = match level {
        1..=3 => 4,
        4..=7 => 32,
        _ => 128,
    };
    let mut bits = Bits::default();
    for slice in raw.chunks(32767) {
        p.check()?;
        block(slice, &mut bits, depth);
        if bits.bytes.len() >= raw.len() {
            return Ok(Vec::new());
        }
    }
    Ok(bits.finish())
}
