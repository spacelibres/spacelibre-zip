//! Pack-Ice reads bits and literal bytes from a shared cursor, back to front.
//! Older variants use 32-bit words, newer ones use bytes.
use super::*;

struct Reader<'a> {
    rest: &'a [u8],
    bits: u32,
    left: usize,
    width: usize,
}
impl<'a> Reader<'a> {
    fn new(data: &'a [u8], width: usize) -> Result<Self> {
        let mut r = Self {
            rest: data,
            bits: 0,
            left: 0,
            width,
        };
        r.refill()?;
        // The least significant set bit marks the end of the first group.
        if r.bits == 0 {
            return Err(Error::Changed);
        }
        r.left = 31 - r.bits.trailing_zeros() as usize;
        Ok(r)
    }
    fn pop(&mut self, n: usize) -> Result<&'a [u8]> {
        let split = self.rest.len().checked_sub(n).ok_or(Error::Changed)?;
        let (rest, tail) = self.rest.split_at(split);
        self.rest = rest;
        Ok(tail)
    }
    fn refill(&mut self) -> Result<()> {
        self.left = self.width;
        self.bits = if self.width == 8 {
            u32::from(self.pop(1)?[0]) << 24
        } else {
            u32::from_be_bytes(self.pop(4)?.try_into().unwrap())
        };
        Ok(())
    }
    fn get(&mut self, n: usize) -> Result<usize> {
        let mut v = 0;
        for _ in 0..n {
            if self.left == 0 {
                self.refill()?;
            }
            v = (v << 1) | (self.bits >> 31) as usize;
            self.left -= 1;
            self.bits <<= 1;
        }
        Ok(v)
    }
    fn cascade(&mut self, widths: &[usize]) -> Result<usize> {
        let mut sum = 0;
        for &width in widths {
            let v = self.get(width)?;
            sum += v;
            if v < (1 << width) - 1 {
                break;
            }
        }
        Ok(sum)
    }
    fn pair(&mut self) -> Result<(usize, usize)> {
        let slot = self.cascade(&[1; 4])?;
        let count = [2, 3, 4, 6, 10][slot] + self.get([0, 0, 1, 2, 10][slot])?;
        let offset = if count == 2 {
            if self.get(1)? == 0 {
                self.get(6)?
            } else {
                64 + self.get(9)?
            }
        } else {
            match self.cascade(&[1, 1])? {
                0 => 32 + self.get(8)?,
                1 => self.get(5)?,
                _ => 288 + self.get(12)?,
            }
        };
        let distance = if self.width == 32 {
            offset + count
        } else if offset == 0 {
            1
        } else {
            offset + count - 1
        };
        Ok((count, distance))
    }
}

fn planes(chunk: &mut [u8]) {
    let mut planes = [0u16; 4];
    for pair in chunk.as_chunks::<2>().0.iter().rev() {
        let v = u16::from_be_bytes([pair[0], pair[1]]);
        for i in 0..16 {
            planes[i % 4] = (planes[i % 4] << 1) | ((v >> (15 - i)) & 1);
        }
    }
    for (dst, word) in chunk.as_chunks_mut::<2>().0.iter_mut().zip(planes) {
        dst.copy_from_slice(&word.to_be_bytes());
    }
}

pub(super) fn expand(
    src: &[u8],
    size: usize,
    version: u8,
    width: usize,
    p: &Progress,
) -> Result<Vec<u8>> {
    let mut r = Reader::new(src, width)?;
    let mut out = vec![0; size];
    let mut at = size;
    let mut check = 0;
    loop {
        if size - at >= check {
            p.check()?;
            check = size - at + 16384;
        }
        if r.get(1)? != 0 {
            let n = 1 + if version == 0 {
                r.cascade(&[1, 2, 2, 3, 10])?
            } else {
                r.cascade(&[1, 2, 2, 3, 8, 15])?
            };
            let start = at.checked_sub(n).ok_or(Error::Changed)?;
            out[start..at].copy_from_slice(r.pop(n)?);
            at = start;
        }
        if at == 0 {
            break;
        }
        let (count, distance) = r.pair()?;
        if count > at || distance > size - at {
            return Err(Error::Changed);
        }
        // Move the output cursor before indexing the already decoded suffix.
        // Distance one repeats its first byte, including overlapping copies.
        for _ in 0..count {
            at -= 1;
            out[at] = out[at + distance];
        }
    }
    if version != 0 && r.left + r.rest.len() * 8 > 0 && r.get(1)? != 0 {
        let n = if version == 2 && r.left + r.rest.len() * 8 >= 17 && r.get(1)? != 0 {
            (r.get(16)? + 1) * 8
        } else {
            32000
        };
        let start = size.checked_sub(n).ok_or(Error::Changed)?;
        for block in out[start..].as_chunks_mut::<8>().0 {
            planes(block);
        }
    }
    if !r.rest.is_empty() || r.left != 0 {
        return Err(Error::Changed);
    }
    Ok(out)
}
