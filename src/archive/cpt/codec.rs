use super::*;

// Compact Pro's RLE marker is a pair. A zero count quotes the pair,
// otherwise the count includes the last byte already emitted.
pub(super) fn encode(src: &[u8], p: &Progress) -> Result<Vec<u8>> {
    let mut dst = Vec::with_capacity(src.len());
    let mut i = 0;
    let mut next = 0;
    while i < src.len() {
        if i >= next {
            p.check()?;
            next = i + 65536;
        }
        if src[i..].starts_with(&[0x81, 0x82]) {
            dst.extend([0x81, 0x82, 0]);
            i += 2;
            continue;
        }
        let b = src[i];
        let mut n = 1;
        while n < 255 && src.get(i + n) == Some(&b) {
            n += 1;
        }
        dst.push(b);
        if n >= 5 {
            dst.extend([0x81, 0x82, n as u8]);
            i += n;
        } else {
            i += 1;
            if i == src.len() && b == 0x81 {
                dst.push(0);
            }
        }
    }
    Ok(dst)
}

struct Output {
    bytes: Vec<u8>,
    limit: usize,
    state: u8,
}
impl Output {
    fn push(&mut self, b: u8) -> Result<()> {
        if self.bytes.len() >= self.limit {
            return Err(Error::Changed);
        }
        if self.state == 2 {
            self.state = 0;
            match b {
                0 => self.bytes.extend([0x81, 0x82]),
                1 => return Err(Error::Changed),
                n => {
                    let value = *self.bytes.last().ok_or(Error::Changed)?;
                    let end = self.bytes.len() + n as usize - 1;
                    if end > self.limit {
                        return Err(Error::Changed);
                    }
                    self.bytes.resize(end, value);
                }
            }
        } else {
            if self.state == 1 {
                if b == 0x82 {
                    self.state = 2;
                    return Ok(());
                }
                self.bytes.push(0x81);
                self.state = 0;
                if self.bytes.len() == self.limit && b == 0 {
                    return Ok(());
                }
            }
            if b == 0x81 {
                self.state = 1;
            } else {
                self.bytes.push(b);
            }
        }
        if self.bytes.len() > self.limit {
            return Err(Error::Changed);
        }
        Ok(())
    }
}

struct Bits<'a> {
    src: &'a [u8],
    bit: usize,
}
impl Bits<'_> {
    fn get(&mut self, n: usize) -> Result<usize> {
        let mut v = 0;
        for _ in 0..n {
            let b = self.src.get(self.bit / 8).ok_or(Error::Changed)?;
            v = v * 2 + ((b >> (7 - self.bit % 8)) & 1) as usize;
            self.bit += 1;
        }
        Ok(v)
    }
}

// Canonical, most-significant bit first. The table stores two lengths per byte.
struct Code {
    first: [usize; 16],
    groups: [Vec<usize>; 16],
}
impl Code {
    fn read(bits: &mut Bits<'_>, max: usize) -> Result<Self> {
        let n = bits.get(8)? * 2;
        if n > max {
            return Err(Error::Changed);
        }
        let mut groups: [Vec<usize>; 16] = Default::default();
        for i in 0..n {
            let length = bits.get(4)?;
            if length != 0 {
                groups[length].push(i);
            }
        }
        let mut first = [0; 16];
        for i in 1..16 {
            first[i] = (first[i - 1] + groups[i - 1].len()) * 2;
            if first[i] + groups[i].len() > 1 << i {
                return Err(Error::Changed);
            }
        }
        Ok(Self { first, groups })
    }
    fn symbol(&self, bits: &mut Bits<'_>) -> Result<usize> {
        let mut code = 0;
        for i in 1..16 {
            code = code * 2 + bits.get(1)?;
            if let Some(&symbol) = self.groups[i].get(code.wrapping_sub(self.first[i])) {
                return Ok(symbol);
            }
        }
        Err(Error::Changed)
    }
}

pub(super) fn decode(src: &[u8], size: usize, lzh: bool, p: &Progress) -> Result<Vec<u8>> {
    let mut out = Output {
        bytes: Vec::with_capacity(size),
        limit: size,
        state: 0,
    };
    if lzh {
        let mut bits = Bits { src, bit: 0 };
        let mut history = [0u8; 8192];
        let mut pos = 0usize;
        while out.bytes.len() < size {
            p.check()?;
            let literal = Code::read(&mut bits, 256)?;
            let length = Code::read(&mut bits, 64)?;
            let high = Code::read(&mut bits, 128)?;
            let start = bits.bit / 8;
            let mut cost = 0;
            while cost < 0x1fff0 && out.bytes.len() < size {
                if cost % 4096 < 3 {
                    p.check()?;
                }
                if bits.get(1)? == 1 {
                    let b = literal.symbol(&mut bits)? as u8;
                    history[pos & 8191] = b;
                    pos += 1;
                    out.push(b)?;
                    cost += 2;
                } else {
                    let n = length.symbol(&mut bits)?;
                    if n == 0 {
                        return Err(Error::Changed);
                    }
                    let distance = high.symbol(&mut bits)? * 64 + bits.get(6)?;
                    for _ in 0..n {
                        let b = history[pos.wrapping_sub(distance) & 8191];
                        history[pos & 8191] = b;
                        pos += 1;
                        out.push(b)?;
                    }
                    cost += 3;
                }
            }
            let end = bits.bit.div_ceil(8);
            if out.bytes.len() < size {
                // Each coded block ends on a word boundary plus one lookahead word.
                bits.bit = (start + (end - start).next_multiple_of(2) + 2) * 8;
            } else if src.len() - end > 3 {
                return Err(Error::Changed);
            }
        }
    } else {
        for block in src.chunks(65536) {
            p.check()?;
            for &b in block {
                out.push(b)?;
            }
        }
    }
    if out.bytes.len() != size || out.state != 0 {
        return Err(Error::Changed);
    }
    Ok(out.bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn markers_and_runs() {
        let p = Progress::default();
        for b in [0, 0x81, 0x82, 255] {
            for n in [1, 2, 4, 5, 254, 255, 256, 511, 65537] {
                for tail in [&[][..], &[0x82, 0x81, 0x82, 0, 0x81], &[0x81, 0x81, 0x82]] {
                    let mut src = vec![b; n];
                    src.extend(tail);
                    let encoded = encode(&src, &p).unwrap();
                    assert_eq!(decode(&encoded, src.len(), false, &p).unwrap(), src);
                }
            }
        }
        for bad in [
            &[0x81][..],
            &[0x81, 0x82],
            &[0x81, 0x82, 4],
            &[1, 0x81, 0x82, 255],
        ] {
            assert!(decode(bad, 2, false, &p).is_err());
        }
        assert!(decode(&[2, 0x11, 0x11], 1, true, &p).is_err());
    }
}
