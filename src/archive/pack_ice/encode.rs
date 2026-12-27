//! Atari Pack-Ice, byte-oriented ICE! framing. The decoder runs backwards.
//! Emit each field least significant bit first, with a final anchor bit.
use super::*;

#[derive(Default)]
struct Writer {
    bytes: Vec<u8>,
    bits: u32,
    used: usize,
}
impl Writer {
    fn push(&mut self, value: usize, width: usize) {
        self.bits |= (value as u32) << self.used;
        self.used += width;
        while self.used >= 8 {
            self.bytes.push(self.bits as u8);
            self.bits >>= 8;
            self.used -= 8;
        }
    }
    fn literals(&mut self, raw: &[u8]) -> Result<()> {
        if raw.is_empty() {
            self.push(0, 1);
            return Ok(());
        }
        if raw.len() > 33037 {
            return Err(Error::PackIceRun);
        }
        self.bytes.extend_from_slice(raw);
        let mut len = raw.len() - 1;
        let mut prefix = 0;
        for width in [1, 2, 2, 3, 8, 15] {
            let max = (1 << width) - 1;
            if len < max || width == 15 {
                self.push(len, width);
                self.push((1 << (prefix + 1)) - 1, prefix + 1);
                return Ok(());
            }
            prefix += width;
            len -= max;
        }
        Err(Error::PackIceRun)
    }
    fn pair(&mut self, count: usize, distance: usize) {
        if count == 2 {
            let d = distance - 1;
            if d < 64 {
                self.push(d, 7);
            } else {
                self.push(512 + d - 64, 10);
            }
            self.push(0, 1);
            return;
        }
        let d = if distance == 1 {
            0
        } else {
            distance + 1 - count
        };
        match d {
            0..=31 => {
                self.push(d, 5);
                self.push(2, 2);
            }
            32..=287 => self.push(d - 32, 9),
            _ => {
                self.push(d - 288, 12);
                self.push(3, 2);
            }
        }
        match count {
            3 => self.push(2, 2),
            4..=5 => self.push(12 + count - 4, 4),
            6..=9 => self.push(56 + count - 6, 6),
            _ => self.push((15 << 10) + count - 10, 14),
        }
    }
    fn finish(mut self) -> Vec<u8> {
        self.bytes
            .push((((self.bits << 1) | 1) << (7 - self.used)) as u8);
        self.bytes
    }
}

pub(super) fn encode(src: &[u8], p: &Progress) -> Result<Vec<u8>> {
    if src.is_empty() {
        return Err(Error::PackIceRun);
    }
    // Find future occurrences since matches refer to bytes to the right.
    let mut next = vec![0u16; src.len()];
    let mut head = vec![usize::MAX; 65536];
    for i in (0..src.len() - 1).rev() {
        if i.is_multiple_of(65536) {
            p.check()?;
        }
        let key = u16::from_le_bytes([src[i], src[i + 1]]) as usize;
        let gap = head[key] - i;
        if gap <= 5415 {
            next[i] = gap as u16;
        }
        head[key] = i;
    }
    let mut out = Writer::default();
    out.push(0, 1); // No bitplane transform.
    let mut literal = 0;
    let mut i = 0;
    let mut check = 0;
    while i + 2 < src.len() {
        if i >= check {
            check = i + 8192;
            p.check()?;
        }
        let mut best = 0;
        let mut distance = 0;
        let mut k = i;
        for _ in 0..64 {
            if next[k] == 0 {
                break;
            }
            k += next[k] as usize;
            let d = k - i;
            if d > 5415 {
                break;
            }
            let limit = (src.len() - k)
                .min(1033)
                .min(if d == 1 { usize::MAX } else { d });
            if limit <= best {
                continue;
            }
            let mut n = 2;
            while n < limit && src[i + n] == src[k + n] {
                n += 1;
            }
            let fits = if n == 2 { d <= 576 } else { d <= n + 4382 };
            if n > best && fits {
                best = n;
                distance = d;
                if best == 1033 {
                    break;
                }
            }
        }
        if best > 0 {
            out.literals(&src[literal..i])?;
            out.pair(best, distance);
            i += best;
            literal = i;
        } else {
            i += 1;
        }
    }
    out.literals(&src[literal..])?;
    Ok(out.finish())
}
