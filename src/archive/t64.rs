//! C64S T64 tape images. The first two bytes of a PRG are stored in the
//! directory record, not duplicated in the contiguous tape data.
use super::{extended::Mode, *};
use std::io::{Seek, SeekFrom};
use unarc_rs::cbm::{CbmFileType, entry_name};

const HEADER: usize = 64;
const SLOT: usize = 32;
const MAX_WRITE: usize = 63;
const SIGNATURE: &[u8] = b"C64S tape image file";

fn word(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

fn program_name(e: &Entry) -> Result<&str> {
    if e.dir || e.name.contains('/') {
        return Err(Error::FlatOnly);
    }
    e.name
        .strip_suffix(".prg")
        .filter(|name| {
            (1..=16).contains(&name.len())
                && name.trim() == *name
                && name.bytes().all(|b| {
                    b.is_ascii_uppercase() || b.is_ascii_digit() || matches!(b, b' ' | b'-')
                })
        })
        .ok_or_else(|| Error::PrgName(e.name.clone()))
}

pub(super) fn write(
    out: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    p: &Progress,
) -> Result<()> {
    if entries.len() > MAX_WRITE {
        return Err(Error::Limit);
    }
    let mut head = [0u8; HEADER];
    head[..SIGNATURE.len()].copy_from_slice(SIGNATURE);
    head[32..34].copy_from_slice(&0x0101u16.to_le_bytes());
    let count = entries.len() as u16;
    head[34..36].copy_from_slice(&count.to_le_bytes());
    head[36..38].copy_from_slice(&count.to_le_bytes());
    head[40..].fill(b' ');
    head[40..54].copy_from_slice(b"SPACELIBRE ZIP");
    out.write_all(&head)?;
    let mut records = vec![[0; SLOT]; entries.len()];
    let data_start = HEADER + SLOT * entries.len();
    out.seek(SeekFrom::Start(data_start as u64))?;
    let mut pos = data_start as u32;
    for ((e, path), record) in entries.iter().zip(paths).zip(&mut records) {
        p.check()?;
        let name = program_name(e)?;
        let range_error = || Error::PrgAddress(e.name.clone());
        if !(3..=65537).contains(&e.size) {
            return Err(range_error());
        }
        let mut bytes = Vec::with_capacity(e.size as usize);
        pack::input(path, e, p)?.read_to_end(&mut bytes)?;
        let data = &bytes[2..];
        let end = word(&bytes)
            .checked_add(data.len() as u16)
            .ok_or_else(range_error)?;
        record[..2].copy_from_slice(&[1, 0x82]);
        record[2..4].copy_from_slice(&bytes[..2]);
        record[4..6].copy_from_slice(&end.to_le_bytes());
        record[8..12].copy_from_slice(&pos.to_le_bytes());
        record[16..].fill(b' ');
        record[16..16 + name.len()].copy_from_slice(name.as_bytes());
        out.write_all(data)?;
        pos += data.len() as u32;
    }
    out.seek(SeekFrom::Start(HEADER as u64))?;
    out.write_all(records.as_flattened())?;
    out.seek(SeekFrom::Start(pos.into()))?;
    Ok(())
}

struct Record {
    name: String,
    address: u16,
    end: u16,
    offset: u64,
    length: u64,
}

fn parse(record: &[u8; SLOT]) -> Result<Record> {
    if record[0] != 1 {
        return Err(Error::Unsupported);
    }
    let kind = match record[1] {
        0x81 => CbmFileType::Seq,
        0x82 | 0x02 | 0x01 => CbmFileType::Prg,
        0x83 => CbmFileType::Usr,
        _ => return Err(Error::Unsupported),
    };
    let raw = &record[16..];
    let len = raw
        .iter()
        .rposition(|b| !matches!(b, 0 | 0xa0 | b' '))
        .map_or(0, |i| i + 1);
    let stem = &raw[..len];
    // Do not let PETSCII display substitutions silently hide path syntax.
    if stem.is_empty()
        || stem == b"."
        || stem == b".."
        || stem
            .iter()
            .any(|b| matches!(b, 0 | 0xa0 | b'/' | b'\\' | b':'))
    {
        return Err(Error::Unsafe(String::from_utf8_lossy(stem).into_owned()));
    }
    let name = portable(&entry_name(stem, kind))?;
    Ok(Record {
        name,
        address: word(&record[2..]),
        end: word(&record[4..]),
        offset: u32::from_le_bytes(record[8..12].try_into().unwrap()).into(),
        length: 0,
    })
}

fn directory(file: &mut File, p: &Progress) -> Result<Vec<Record>> {
    let size = file.metadata()?.len();
    if size > 256 << 20 {
        return Err(Error::Limit);
    }
    let mut head = [0; HEADER];
    file.read_exact(&mut head)?;
    if !(head.starts_with(b"C64S") || head.starts_with(b"C64 "))
        || !head[..32]
            .windows(4)
            .any(|w| w.eq_ignore_ascii_case(b"tape"))
        || !matches!(word(&head[32..]), 0x0100 | 0x0101 | 0x0200)
    {
        return Err(Error::Unsupported);
    }
    let slots = usize::from(word(&head[34..]));
    let used = usize::from(word(&head[36..]));
    let data_start = (HEADER + SLOT * slots) as u64;
    if slots == 0 || used > slots || data_start > size {
        return Err(Error::Changed);
    }
    let mut entries = Vec::with_capacity(used);
    for _ in 0..slots {
        p.check()?;
        let mut raw = [0; SLOT];
        file.read_exact(&mut raw)?;
        if raw[0] != 0 {
            entries.push(parse(&raw)?);
        }
    }
    // Some producers leave the used count unset.
    if used != 0 && used != entries.len() {
        return Err(Error::Changed);
    }
    // CONV64 wrote C3C6 for every end address. Only apply the workaround
    // to a matching legacy header or a repeated sentinel across the image.
    let conv64 =
        (head.starts_with(b"C64 ") || entries.len() > 1) && entries.iter().all(|e| e.end == 0xc3c6);
    let mut order: Vec<_> = (0..entries.len()).collect();
    order.sort_unstable_by_key(|&i| entries[i].offset);
    let mut next = size;
    for i in order.into_iter().rev() {
        let e = &mut entries[i];
        if e.offset < data_start || e.offset >= next {
            return Err(Error::Changed);
        }
        let available = next - e.offset;
        let end = if e.end == 0 { 65536 } else { u64::from(e.end) };
        let start = u64::from(e.address);
        e.length = if conv64 {
            available
        } else {
            end.checked_sub(start).ok_or(Error::Changed)?
        };
        if e.length == 0 || e.length > available || start + e.length > 65536 {
            return Err(Error::Changed);
        }
        next = e.offset;
    }
    Ok(entries)
}

pub(super) fn visit(mut file: File, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    for e in directory(&mut file, p)? {
        p.check()?;
        let entry = Entry {
            name: e.name,
            dir: false,
            size: e.length + 2,
            packed: Some(e.length),
            encrypted: false,
        };
        if mode.wants(&entry.name)? {
            file.seek(SeekFrom::Start(e.offset))?;
            let load = e.address.to_le_bytes();
            mode.entry(
                entry,
                &mut load.as_slice().chain((&mut file).take(e.length)),
            )?;
        } else {
            mode.entry(entry, &mut io::empty())?;
        }
    }
    Ok(())
}
