//! Traditional single-part uuencode and xxencode, including the stored filename.
use super::*;
use std::io::{BufRead, BufWriter, Seek};
const XX: &[u8; 64] = b"+-0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
fn encode_digit(k: Kind, value: u8) -> u8 {
    match (k, value & 63) {
        (Kind::Xxe, n) => XX[n as usize],
        (_, 0) => b'\x60',
        (_, n) => b' ' + n,
    }
}
fn digit(k: Kind, c: u8) -> Result<u8> {
    match (k, c) {
        (Kind::Xxe, _) => XX
            .iter()
            .position(|b| *b == c)
            .map(|v| v as u8)
            .ok_or(Error::Changed),
        (_, 32..=96) => Ok((c - 32) & 63),
        _ => Err(Error::Changed),
    }
}
pub(super) fn encode(out: &mut File, k: Kind, e: &Entry, mut input: impl Read) -> Result<()> {
    let mut w = BufWriter::new(out);
    writeln!(w, "begin 644 {}", e.name)?;
    let mut left = e.size;
    while left > 0 {
        let n = left.min(45) as usize;
        let mut block = [0; 45];
        input.read_exact(&mut block[..n])?;
        w.write_all(&[encode_digit(k, n as u8)])?;
        for chunk in block.as_chunks::<3>().0.iter().take(n.div_ceil(3)) {
            let (a, b, c) = (chunk[0], chunk[1], chunk[2]);
            w.write_all(
                &[a >> 2, a << 4 | b >> 4, b << 2 | c >> 6, c].map(|v| encode_digit(k, v)),
            )?;
        }
        w.write_all(b"\n")?;
        left -= n as u64;
    }
    w.write_all(&[encode_digit(k, 0)])?;
    w.write_all(b"\nend\n")?;
    w.flush()?;
    Ok(())
}
fn line(r: &mut BufReader<File>) -> Result<Vec<u8>> {
    let mut bytes = vec![];
    let n = r.take(4097).read_until(b'\n', &mut bytes)?;
    if n == 0 || n > 4096 {
        return Err(Error::Changed);
    }
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
    Ok(bytes)
}
pub(super) fn decode(file: File, k: Kind, p: &Progress) -> Result<(Entry, File)> {
    let mut r = BufReader::new(file);
    let header = line(&mut r)?;
    let mut parts = std::str::from_utf8(&header)
        .map_err(|_| Error::Changed)?
        .splitn(3, ' ');
    if parts.next() != Some("begin")
        || !parts
            .next()
            .is_some_and(|n| u16::from_str_radix(n, 8).is_ok())
    {
        return Err(Error::Changed);
    }
    let name = portable(parts.next().ok_or(Error::Changed)?)?;
    let mut out = BufWriter::new(tempfile::tempfile()?);
    let mut size = 0;
    loop {
        p.check()?;
        let row = line(&mut r)?;
        let n = digit(k, *row.first().ok_or(Error::Changed)?)? as usize;
        if n == 0 {
            break;
        }
        if n > 63 || row.len() != 1 + n.div_ceil(3) * 4 {
            return Err(Error::Changed);
        }
        size += n as u64;
        if size > MAX_BYTES {
            return Err(Error::Limit);
        }
        let mut left = n;
        for c in row[1..].as_chunks::<4>().0 {
            let (a, b, c, d) = (
                digit(k, c[0])?,
                digit(k, c[1])?,
                digit(k, c[2])?,
                digit(k, c[3])?,
            );
            let raw = [a << 2 | b >> 4, b << 4 | c >> 2, c << 6 | d];
            out.write_all(&raw[..left.min(3)])?;
            left = left.saturating_sub(3);
        }
    }
    if line(&mut r)? != b"end" {
        return Err(Error::Changed);
    }
    out.rewind()?;
    Ok((
        Entry {
            name,
            dir: false,
            size,
            packed: None,
            encrypted: false,
        },
        out.into_inner().map_err(|e| e.into_error())?,
    ))
}
