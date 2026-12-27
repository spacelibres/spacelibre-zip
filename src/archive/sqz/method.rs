//! SQZ method 1. Each block has a 14-bit token count and canonical trees.
use super::*;

#[derive(Default)]
struct Bits {
    buf: Vec<u8>,
    acc: u32,
    count: u8,
}
impl Bits {
    fn put(&mut self, value: usize, n: u8) {
        self.acc = (self.acc << n) | value as u32;
        self.count += n;
        while self.count >= 8 {
            self.count -= 8;
            self.buf.push((self.acc >> self.count) as u8);
        }
    }
    fn header(&mut self, tokens: usize) {
        self.put(tokens, 14);
        // Two pre-tree symbols, 10 and 11, encode widths 8 and 9.
        self.put(12, 5);
        for i in 0..12 {
            self.put(usize::from(i >= 10), 3);
            if i == 2 {
                self.put(0, 2);
            }
        }
        // 128 short codes and 256 long codes fill the tree exactly.
        self.put(384, 9);
        for _ in 0..8 {
            self.put(0, 16);
        }
        for _ in 0..16 {
            self.put(65535, 16);
        }
        // All sixteen distance classes are four bits.
        self.put(16, 5);
        for _ in 0..16 {
            self.put(4, 3);
        }
    }
    fn token(&mut self, symbol: usize, distance: usize) {
        if symbol < 128 {
            self.put(symbol, 8);
        } else {
            self.put(symbol + 128, 9);
        }
        if distance > 0 {
            let pos = distance - 1;
            let class = usize::BITS - pos.leading_zeros();
            self.put(class as usize, 4);
            if class > 1 {
                let n = class as u8 - 1;
                self.put(pos - (1 << n), n);
            }
        }
    }
}

pub(super) fn compress(src: &[u8], p: &Progress) -> Result<Vec<u8>> {
    let mut out = Bits::default();
    let mut recent = vec![usize::MAX; 65536];
    let mut tokens = Vec::with_capacity(16383);
    let mut i = 0;
    let mut next = 0;
    while i < src.len() {
        if i >= next {
            p.check()?;
            next = i + 16384;
        }
        let mut token = (src[i] as usize, 0);
        let mut consumed = 1;
        if i + 3 <= src.len() {
            let key = u32::from_le_bytes([src[i], src[i + 1], src[i + 2], 0])
                .wrapping_mul(2654435761)
                >> 16;
            let old = std::mem::replace(&mut recent[key as usize], i);
            if old < i && i - old <= 32768 {
                let mut n = 0;
                let cap = (src.len() - i).min(130);
                while n < cap && src[i + n] == src[old + n] {
                    n += 1;
                }
                if n >= 4 || n == 3 && i - old <= 256 {
                    token = (n + 253, i - old);
                    consumed = n;
                }
            }
        }
        tokens.push(token);
        i += consumed;
        if tokens.len() == 16383 || i == src.len() {
            out.header(tokens.len());
            for (symbol, dist) in tokens.drain(..) {
                out.token(symbol, dist);
            }
        }
    }
    if out.count != 0 {
        out.put(0, 8 - out.count);
    }
    Ok(out.buf)
}
