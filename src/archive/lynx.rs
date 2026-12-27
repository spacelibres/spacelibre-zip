//! Commodore Lynx archives. Directory and file offsets are in 254-byte blocks.
//! File contents (including PRG load addresses) are copied without compression.
use super::{extended::Mode, *};
use std::io::{Seek, SeekFrom};
use unarc_rs::cbm::{CbmFileType, entry_name};
const BLOCK: u64 = 254;
const DIRECTORY_LIMIT: u64 = 1 << 20;
const SIGNATURE: &str = "*LYNX BY SPACELIBRE ZIP*";

pub(super) fn write(
    out: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    p: &Progress,
) -> Result<()> {
    if entries.is_empty() || entries.len() > 4096 {
        return Err(Error::Limit);
    }
    // One tokenized BASIC line: 10 PRINT"USE LYNX TO EXTRACT"
    let line = b"\x0a\0\x99\"USE LYNX TO EXTRACT\"\0";
    let mut dir = Vec::from(0x0801u16.to_le_bytes());
    dir.extend((0x0803 + line.len() as u16).to_le_bytes());
    dir.extend(line);
    dir.extend(b"\0\0\r");
    let mark = dir.len();
    write!(dir, "      {SIGNATURE}\r {} \r", entries.len())?;
    let mut stems = HashSet::new();
    for e in entries {
        p.check()?;
        if e.dir || e.name.contains('/') {
            return Err(Error::FlatOnly);
        }
        let invalid = || Error::LynxName(e.name.clone());
        let (stem, ext) = e.name.rsplit_once('.').ok_or_else(invalid)?;
        let kind = match ext {
            "prg" => 'P',
            "seq" => 'S',
            "usr" => 'U',
            _ => return Err(invalid()),
        };
        if !cbm::valid_stem(stem) {
            return Err(invalid());
        }
        if !stems.insert(stem) {
            return Err(Error::Duplicate(stem.into()));
        }
        let blocks = e.size.div_ceil(BLOCK);
        if blocks > u16::MAX as u64 {
            return Err(Error::Limit);
        }
        let last = if blocks == 0 {
            0
        } else {
            (e.size - 1) % BLOCK + 2
        };
        dir.extend(stem.as_bytes());
        dir.resize(dir.len() + 16 - stem.len(), 0xa0);
        write!(dir, "\r {blocks} \r{kind}\r {last} \r")?;
    }
    let blocks = dir.len().div_ceil(BLOCK as usize);
    dir[mark..mark + 4].copy_from_slice(format!("{blocks:>4}").as_bytes());
    dir.resize(blocks * BLOCK as usize, 0);
    out.write_all(&dir)?;
    for (path, e) in paths.iter().zip(entries) {
        p.check()?;
        io::copy(&mut pack::input(path, e, p)?, out)?;
        let pad = (BLOCK - e.size % BLOCK) % BLOCK;
        out.write_all(&[0; BLOCK as usize][..pad as usize])?;
    }
    Ok(())
}

fn line<'a>(dir: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = dir
        .iter()
        .take(81)
        .position(|&b| b == b'\r')
        .ok_or(Error::Changed)?;
    let bytes = &dir[..n];
    *dir = &dir[n + 1..];
    Ok(bytes)
}

fn decimal(bytes: &[u8]) -> Result<u64> {
    let digits = bytes.trim_ascii();
    if !(1..=9).contains(&digits.len()) || !digits.iter().all(u8::is_ascii_digit) {
        return Err(Error::Changed);
    }
    Ok(digits.iter().fold(0, |n, &d| n * 10 + u64::from(d - b'0')))
}

pub(super) fn visit(mut file: File, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    p.check()?;
    let len = file.metadata()?.len();
    let mut data = Vec::new();
    (&mut file).take(1200).read_to_end(&mut data)?;
    let start = if data
        .trim_ascii_start()
        .first()
        .is_some_and(u8::is_ascii_digit)
    {
        0
    } else {
        let mut pos = data
            .windows(3)
            .take(1024)
            .position(|s| s == [0; 3])
            .ok_or(Error::Changed)?
            + 3;
        while data.get(pos) == Some(&0) {
            pos += 1;
        }
        pos + usize::from(data.get(pos) == Some(&b'\r'))
    };
    let mut dir = &data[start..];
    let header = line(&mut dir)?.trim_ascii_start();
    let end = header.iter().take_while(|c| c.is_ascii_digit()).count();
    let mut offset = decimal(&header[..end])? * BLOCK;
    if !header[end..]
        .windows(4)
        .any(|w| w.eq_ignore_ascii_case(b"LYNX"))
    {
        return Err(Error::Changed);
    }
    let count = decimal(line(&mut dir)?)?;
    let first = data.len() - dir.len();
    if count == 0 || offset > len || offset < first as u64 {
        return Err(Error::Changed);
    }
    if offset > DIRECTORY_LIMIT || count > MAX_FILES as u64 {
        return Err(Error::Limit);
    }
    if offset > data.len() as u64 {
        let n = data.len();
        data.resize(offset as usize, 0);
        file.read_exact(&mut data[n..])?;
    }
    let mut dir = &data[first..offset as usize];
    for i in 0..count {
        p.check()?;
        let raw = line(&mut dir)?;
        if !(1..=16).contains(&raw.len())
            || raw.iter().any(|&c| matches!(c, b'/' | b'\\' | b':' | 0))
        {
            return Err(Error::Changed);
        }
        let blocks = decimal(line(&mut dir)?)?;
        let kind = match line(&mut dir)?.trim_ascii() {
            b"P" => CbmFileType::Prg,
            b"S" => CbmFileType::Seq,
            b"U" => CbmFileType::Usr,
            b"D" => CbmFileType::Del,
            b"R" => CbmFileType::Rel,
            _ => return Err(Error::Unsupported),
        };
        let name = portable(&entry_name(raw, kind))?;
        let mut n = blocks;
        let mut start = offset;
        if kind == CbmFileType::Rel {
            let record = decimal(line(&mut dir)?)?;
            // Side sectors precede the records. Each indexes 1..120 data sectors.
            let sides = blocks.div_ceil(121);
            n -= sides;
            if !(1..=254).contains(&record) || n == 0 || n.div_ceil(120) != sides {
                return Err(Error::Changed);
            }
            start += sides * BLOCK;
        }
        offset += blocks * BLOCK;
        let last = i + 1 == count;
        // Older archives can omit the last length. Only infer it on an
        // empty directory tail. Never shorten a declared length to fit EOF.
        let size = if last && dir.iter().all(|&b| matches!(b, 0 | b' ')) {
            len.checked_sub(start).ok_or(Error::Changed)?
        } else {
            match (n, decimal(line(&mut dir)?)?) {
                (0, 0) => 0,
                (1.., used @ 2..=255) => (n - 1) * BLOCK + used - 1,
                _ => return Err(Error::Changed),
            }
        };
        if size.div_ceil(BLOCK) != n || start + size > len || (last && len > offset) {
            return Err(Error::Changed);
        }
        file.seek(SeekFrom::Start(start))?;
        mode.entry(
            Entry {
                name,
                size,
                dir: false,
                packed: Some(size),
                encrypted: false,
            },
            &mut (&mut file).take(size),
        )?;
    }
    Ok(())
}
