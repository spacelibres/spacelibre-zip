#[path = "patch_sig.rs"]
mod signature;
use sha2::{Digest, Sha256};
pub use signature::*;
use std::io::{self, Read};
fn word(input: &mut impl Read) -> io::Result<usize> {
    let mut b = [0; 4];
    input.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b) as usize)
}
fn gap(input: &mut impl Read, out: &mut Vec<u8>) -> io::Result<()> {
    let n = word(input)?;
    if n > LIMIT - out.len() {
        return Err(invalid());
    }
    let start = out.len();
    out.resize(start + n, 0);
    input.read_exact(&mut out[start..])
}
pub fn rebuild(
    body: &[u8],
    mut source: impl FnMut(&str) -> io::Result<Vec<u8>>,
    mut pack: impl FnMut(&[u8], &mut Vec<u8>) -> io::Result<()>,
) -> io::Result<Vec<u8>> {
    let mut input = flate2::read::DeflateDecoder::new(body);
    let mut out = Vec::new();
    let count = word(&mut input)?;
    if !(1..=64).contains(&count) {
        return Err(invalid());
    }
    let mut budget = LIMIT;
    for _ in 0..count {
        gap(&mut input, &mut out)?;
        let mut name = [0; 256];
        let n = word(&mut input)?;
        if n == 0 || n > name.len() {
            return Err(invalid());
        }
        input.read_exact(&mut name[..n])?;
        let old = source(std::str::from_utf8(&name[..n]).map_err(|_| invalid())?)?;
        let mut hash = [0; 32];
        input.read_exact(&mut hash)?;
        if Sha256::digest(&old)[..] != hash {
            return Err(invalid());
        }
        let size = word(&mut input)?;
        budget = budget.checked_sub(size).ok_or_else(invalid)?;
        let mut data = vec![0; size];
        let mut at = 0;
        while at < size {
            let start = word(&mut input)?;
            let op = word(&mut input)?;
            let len = op & 0x7fff_ffff;
            if len == 0 || len > size - at || start > old.len() {
                return Err(invalid());
            }
            let dest = &mut data[at..at + len];
            if op & 0x8000_0000 != 0 {
                if len > old.len() - start {
                    return Err(invalid());
                }
                dest.copy_from_slice(&old[start..start + len]);
            } else {
                input.read_exact(dest)?;
                for (a, &b) in dest.iter_mut().zip(&old[start..]) {
                    *a = a.wrapping_add(b)
                }
            }
            at += len;
        }
        drop(old);
        pack(&data, &mut out)?;
        if out.len() > LIMIT {
            return Err(invalid());
        }
    }
    gap(&mut input, &mut out)?;
    if input.read(&mut [0])? != 0 {
        return Err(invalid());
    }
    Ok(out)
}
