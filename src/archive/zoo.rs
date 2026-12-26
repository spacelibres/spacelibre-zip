//! ZOO 2.10 type 2 directory records with absolute, forward-only links.
use super::*;
use std::{
    collections::HashMap,
    io::{BufWriter, Seek, SeekFrom},
};

const TAG: [u8; 5] = *b"\xdc\xa7\xc4\xfd\x02";
const LEADER: &[u8] = b"@)#(\0";
const FIXED: usize = 56;
const RECORD: usize = FIXED + 10; // no long name, directory, attributes or versions

// Standard LZD reserves 256 for CLEAR and 257 for EOF. Clear early so even
// readers with a 12-bit dictionary can decode our streams without a 13-bit code.
struct Lzd {
    dict: HashMap<(u16, u8), u16>,
    bits: dos::Bits,
    width: u8,
    prefix: Option<u16>,
}
impl Lzd {
    fn start(dst: &mut impl Write) -> io::Result<Self> {
        let mut bits = dos::Bits::default();
        bits.put(dst, 256, 9)?;
        Ok(Self {
            dict: HashMap::with_capacity(4096),
            bits,
            width: 9,
            prefix: None,
        })
    }
    fn emit(&mut self, dst: &mut impl Write, code: u16) -> io::Result<u16> {
        self.bits.put(dst, code, self.width)?;
        let next = 258 + self.dict.len() as u16;
        // Decoder inserts one item behind the encoder. The width changes
        // immediately after this code, even when the next code will be EOF.
        if next == 1 << self.width {
            self.width += 1;
        }
        Ok(next)
    }
    fn push(&mut self, dst: &mut impl Write, raw: &[u8]) -> io::Result<()> {
        for &b in raw {
            if let Some(prefix) = self.prefix {
                if let Some(&code) = self.dict.get(&(prefix, b)) {
                    self.prefix = Some(code);
                    continue;
                }
                let next = self.emit(dst, prefix)?;
                if next == 4095 {
                    self.bits.put(dst, 256, self.width)?;
                    self.width = 9;
                    self.dict.clear();
                } else {
                    self.dict.insert((prefix, b), next);
                }
            }
            self.prefix = Some(b.into());
        }
        Ok(())
    }
    fn finish(mut self, dst: &mut impl Write) -> io::Result<()> {
        if let Some(code) = self.prefix {
            self.emit(dst, code)?;
        }
        self.bits.put(dst, 257, self.width)?;
        self.bits.finish(dst)
    }
}

fn member(
    dst: &mut (impl Write + Seek),
    src: &mut impl Read,
    size: u64,
    level: i64,
    p: &Progress,
) -> Result<(u8, u16)> {
    let mut crc = crc16::State::<crc16::ARC>::new();
    if level == 0 || size < 4 {
        dos::blocks(src, size, p, |raw| {
            crc.update(raw);
            dst.write_all(raw)
        })?;
        return Ok((0, crc.get()));
    }
    // The destination is an unpublished scratch file. Try LZD in place.
    // Replay a stable snapshot only if a smaller candidate replaces it.
    let start = dst.stream_position()?;
    let mut copy = tempfile::spooled_tempfile(4 << 20);
    let mut lzd = Lzd::start(dst)?;
    dos::blocks(src, size, p, |raw| {
        crc.update(raw);
        copy.write_all(raw)?;
        lzd.push(dst, raw)
    })?;
    lzd.finish(dst)?;
    let packed = dst.stream_position()? - start;
    let lh_limit = if level >= 9 {
        16 << 20
    } else if level >= 6 {
        4 << 20
    } else {
        0
    };
    if size <= lh_limit {
        copy.rewind()?;
        let mut raw = Vec::with_capacity(size as usize);
        dos::blocks(&mut copy, size, p, |chunk| raw.write_all(chunk))?;
        let lh5 = oxiarc_lzhuf::encode_lzh(&raw, oxiarc_lzhuf::LzhMethod::Lh5)
            .map_err(extended::other)?;
        p.check()?;
        if (lh5.len() as u64) < packed.min(size) {
            dst.seek(SeekFrom::Start(start))?;
            dst.write_all(&lh5)?;
            return Ok((2, crc.get()));
        }
    }
    if packed < size {
        return Ok((1, crc.get()));
    }
    dst.seek(SeekFrom::Start(start))?;
    copy.rewind()?;
    dos::blocks(&mut copy, size, p, |raw| dst.write_all(raw))?;
    Ok((0, crc.get()))
}

fn seal(record: &mut [u8]) {
    let sum = crc16::State::<crc16::ARC>::calculate(record);
    record[54..56].copy_from_slice(&sum.to_le_bytes());
}

pub(super) fn write(
    out: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    level: i64,
    p: &Progress,
) -> Result<()> {
    for e in entries {
        dos::check(e, Error::ZooName)?;
    }
    let mut dst = BufWriter::new(out);
    dst.write_all(b"ZOO 2.10 Archive.\x1a\0\0")?;
    dst.write_all(&TAG[..4])?;
    dst.write_all(&42u32.to_le_bytes())?;
    dst.write_all(&(-42i32).to_le_bytes())?;
    dst.write_all(&[2, 0, 1, 0, 0, 0, 0, 0, 0, 3])?;
    for (e, path) in entries.iter().zip(paths) {
        p.check()?;
        let start = dst.stream_position()?;
        let mut rec = [0u8; RECORD];
        dst.write_all(&rec)?;
        dst.write_all(LEADER)?;
        let offset = dst.stream_position()?;
        let mut src = pack::input(path, e, p)?;
        let (method, crc) = member(&mut dst, &mut src, e.size, level, p)?;
        let end = dst.stream_position()?;
        if end + FIXED as u64 > u32::MAX as u64 {
            return Err(Error::Limit);
        }
        rec[..5].copy_from_slice(&TAG);
        rec[5] = method;
        rec[6..10].copy_from_slice(&(end as u32).to_le_bytes());
        rec[10..14].copy_from_slice(&(offset as u32).to_le_bytes());
        rec[14..18].copy_from_slice(&dos::timestamp(path)?);
        rec[18..20].copy_from_slice(&crc.to_le_bytes());
        rec[20..24].copy_from_slice(&(e.size as u32).to_le_bytes());
        rec[24..28].copy_from_slice(&((end - offset) as u32).to_le_bytes());
        rec[28..30].copy_from_slice(if method == 2 { &[2, 1] } else { &[1, 0] });
        rec[38..38 + e.name.len()].copy_from_slice(e.name.as_bytes());
        rec[51] = 10;
        seal(&mut rec);
        dst.seek(SeekFrom::Start(start))?;
        dst.write_all(&rec)?;
        dst.seek(SeekFrom::Start(end))?;
    }
    let mut terminal = [0u8; FIXED];
    terminal[..5].copy_from_slice(&TAG);
    seal(&mut terminal);
    dst.write_all(&terminal)?;
    // A shorter winner can leave bytes of the previous trial beyond EOF.
    let size = dst.stream_position()?;
    dst.into_inner()
        .map_err(|e| e.into_error())?
        .set_len(size)?;
    Ok(())
}
