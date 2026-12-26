//! Arithmetic bitstream shared by the two HA compression methods.
use super::{Error, Result};
const HALF: u32 = 32768;
const QUARTER: u32 = 16384;

// Arithmetic coding uses inclusive 16-bit endpoints, MSB-first output.
pub(super) struct Coder<'a> {
    lo: u32,
    hi: u32,
    code: u32,
    pending: usize,
    pub(super) input: Option<&'a [u8]>,
    bits: usize,
    pub(super) output: Vec<u8>,
}
impl<'a> Coder<'a> {
    pub(super) fn new(input: Option<&'a [u8]>) -> Result<Self> {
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
    pub(super) fn finish(mut self) -> Vec<u8> {
        self.pending += 1;
        self.emit(self.lo >= QUARTER);
        if self.output.len() < 2 {
            self.output.resize(2, 0)
        }
        self.output
    }
    pub(super) fn target(&self, total: u32) -> u32 {
        ((self.code - self.lo + 1) * total - 1) / (self.hi - self.lo + 1)
    }
    pub(super) fn span(&mut self, start: u32, freq: u32, total: u32) -> Result<()> {
        if freq == 0 || start + freq > total || total > self.hi - self.lo + 1 {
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
    pub(super) fn uniform(&mut self, value: usize, count: usize) -> Result<usize> {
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
