//! SEA ARC and the method 9 extension. Each member has its own DOS header,
//! CRC and choice of compression. The archive ends with a two-byte marker.
use super::dos::{Bits, LIMIT, blocks};
use super::squeeze::{Tree, pack_runs};
use super::*;
use std::{
    collections::HashMap,
    io::{BufWriter, Seek, SeekFrom},
};

struct Lzw {
    dict: HashMap<(u16, u8), u16>,
    prefix: Option<u16>,
    width: u8,
    max: u8,
    bits: Bits,
}
impl Lzw {
    fn new(max: u8) -> Self {
        Self {
            dict: HashMap::with_capacity(1 << max),
            prefix: None,
            width: 9,
            max,
            bits: Bits::default(),
        }
    }
    fn push(&mut self, dst: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
        for &b in bytes {
            if let Some(prefix) = self.prefix {
                if let Some(&code) = self.dict.get(&(prefix, b)) {
                    self.prefix = Some(code);
                    continue;
                }
                self.bits.put(dst, prefix, self.width)?;
                // Code 256 is CLEAR. Freeze a full table. Width changes fall
                // exactly on eight-code boundaries, so no padding is needed.
                let next = 257 + self.dict.len() as u16;
                if next < 1 << self.max {
                    if next == 1 << self.width {
                        self.width += 1;
                    }
                    self.dict.insert((prefix, b), next);
                }
            }
            self.prefix = Some(b.into());
        }
        Ok(())
    }
    fn finish(mut self, dst: &mut impl Write) -> io::Result<u64> {
        if let Some(code) = self.prefix {
            self.bits.put(dst, code, self.width)?;
        }
        self.bits.finish(dst)?;
        Ok(self.bits.size)
    }
}

fn member(
    dst: &mut impl Write,
    src: &mut impl Read,
    size: u64,
    level: i64,
    crc: &mut crc16::State<crc16::ARC>,
    p: &Progress,
) -> Result<u8> {
    if level == 0 || size < 4 {
        blocks(src, size, p, |raw| {
            crc.update(raw);
            dst.write_all(raw)
        })?;
        return Ok(2);
    }
    // Keep one stable copy, spilling to disk for larger members. Count
    // candidates without allocating their encoded payloads.
    let mut copy = tempfile::spooled_tempfile(4 << 20);
    let mut buf = Vec::new();
    let mut freq = [0u64; 257];
    let mut packed = 0;
    let mut trials = (level >= 9).then(|| (Lzw::new(12), Lzw::new(13)));
    blocks(src, size, p, |raw| {
        crc.update(raw);
        copy.write_all(raw)?;
        pack_runs(raw, &mut buf);
        packed += buf.len() as u64;
        if level >= 6 {
            for &b in &buf {
                freq[b as usize] += 1;
            }
        }
        if let Some((crunch, squash)) = &mut trials {
            crunch.push(&mut io::sink(), &buf)?;
            squash.push(&mut io::sink(), raw)?;
        }
        Ok(())
    })?;
    let tree = if level >= 6 && packed <= LIMIT {
        Some(Tree::build(freq))
    } else {
        None
    };
    let mut best = (size, 2);
    best = best.min((packed, 3));
    if let Some(t) = &tree {
        best = best.min((t.size, 4));
    }
    if let Some((crunch, squash)) = trials {
        if packed <= LIMIT {
            best = best.min((1 + crunch.finish(&mut io::sink())?, 8));
        }
        best = best.min((squash.finish(&mut io::sink())?, 9));
    }
    copy.rewind()?;
    let method = best.1;
    match method {
        2 => blocks(&mut copy, size, p, |raw| dst.write_all(raw))?,
        3 => blocks(&mut copy, size, p, |raw| {
            pack_runs(raw, &mut buf);
            dst.write_all(&buf)
        })?,
        4 => {
            let t = tree.ok_or(Error::Changed)?;
            t.encode(dst, &mut copy, size, p)?;
        }
        _ => {
            let mut lzw = Lzw::new(if method == 8 { 12 } else { 13 });
            if method == 8 {
                dst.write_all(&[12])?;
            }
            blocks(&mut copy, size, p, |raw| {
                if method == 8 {
                    pack_runs(raw, &mut buf);
                    lzw.push(dst, &buf)
                } else {
                    lzw.push(dst, raw)
                }
            })?;
            lzw.finish(dst)?;
        }
    }
    Ok(method)
}

pub(super) fn write(
    out: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    level: i64,
    p: &Progress,
) -> Result<()> {
    for e in entries {
        dos::check(e, Error::ArcName)?;
    }
    let mut dst = BufWriter::new(out);
    for (e, path) in entries.iter().zip(paths) {
        p.check()?;
        let mut src = pack::input(path, e, p)?;
        let mut crc = crc16::State::<crc16::ARC>::new();
        let start = dst.stream_position()?;
        let mut header = [0u8; 29];
        dst.write_all(&header)?;
        let method = member(&mut dst, &mut src, e.size, level, &mut crc, p)?;
        let end = dst.stream_position()?;
        let len = end - start - header.len() as u64;
        if len > e.size {
            return Err(Error::Changed);
        }
        header[0] = 0x1a;
        header[1] = method;
        header[2..2 + e.name.len()].copy_from_slice(e.name.as_bytes());
        header[15..19].copy_from_slice(&(len as u32).to_le_bytes());
        header[19..23].copy_from_slice(&dos::timestamp(path)?);
        header[23..25].copy_from_slice(&crc.get().to_le_bytes());
        header[25..].copy_from_slice(&(e.size as u32).to_le_bytes());
        dst.seek(SeekFrom::Start(start))?;
        dst.write_all(&header)?;
        dst.seek(SeekFrom::Start(end))?;
    }
    dst.write_all(&[0x1a, 0])?;
    dst.flush()?;
    Ok(())
}
