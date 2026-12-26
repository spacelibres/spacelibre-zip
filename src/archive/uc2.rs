//! UltraCompressor II, single volume. See docs/README.md for the tested profile.
use super::{
    extended::{Mode, other},
    *,
};
use std::{
    collections::HashMap,
    io::{Cursor, Seek, SeekFrom},
};
#[cfg(test)]
mod tests;
mod ultra;

const LIMIT: usize = 256 << 20;
const DIR_LIMIT: usize = 16 << 20;
const MAGIC: u32 = 0x01b2c3d4;
const ZERO: &[u8] = &[0; 512];

fn checksum(bytes: &[u8]) -> u16 {
    let (words, tail) = bytes.as_chunks::<2>();
    let tail = tail.first().copied().unwrap_or_default();
    words.iter().fold(0xa55a ^ u16::from(tail), |sum, &w| {
        sum ^ u16::from_le_bytes(w)
    })
}

fn word(b: &[u8]) -> u16 {
    u16::from_le_bytes([b[0], b[1]])
}
fn number(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}
fn u32le(v: &mut Vec<u8>, n: u32) {
    v.extend(n.to_le_bytes());
}
fn compress(v: &mut Vec<u8>, size: u32, master: u32) {
    u32le(v, size);
    v.extend(3u16.to_le_bytes());
    u32le(v, master);
}
fn location(v: &mut Vec<u8>, offset: u32) {
    u32le(v, 1);
    u32le(v, offset);
}

fn file_record(dir: &mut Vec<u8>, name: &[u8; 11], date: [u8; 4], size: u32, sum: u16) {
    dir.push(2);
    u32le(dir, 0);
    dir.push(32);
    dir.extend(date);
    dir.extend(name);
    dir.extend([0; 2]);
    u32le(dir, size);
    dir.extend(sum.to_le_bytes());
}

fn finish(out: &mut (impl Write + Seek), mut dir: Vec<u8>, p: &Progress) -> Result<()> {
    dir.push(4);
    dir.extend([0; 21]);
    let start = out.stream_position()?;
    let data = ultra::encode(&dir, p)?;
    let size = start + 10 + data.len() as u64 + 13;
    if size > LIMIT as u64 {
        return Err(Error::Limit);
    }
    let component = size as u32 - 26;
    let mut header = b"UC2\x1a".to_vec();
    u32le(&mut header, component);
    u32le(&mut header, component + MAGIC);
    header.push(0);
    let mut info = Vec::new();
    // As in UC.EXE, let readers use the self-terminating directory. Older
    // table decoders need to peek into the spare header for the final code.
    compress(&mut info, 0, 1);
    out.write_all(&info)?;
    out.write_all(&data)?;
    out.write_all(&header)?;
    location(&mut header, start as u32);
    header.extend(checksum(&dir).to_le_bytes());
    header.push(0);
    header.extend(202u16.to_le_bytes());
    header.extend(200u16.to_le_bytes());
    header.push(0);
    out.rewind()?;
    out.write_all(&header)?;
    out.seek(SeekFrom::End(0))?;
    Ok(())
}

// Use the existing Rust decoder's built-in dictionary without shipping another
// copy. A fixed in-memory stream reads its two halves as back-references. No
// untrusted archive bytes enter this bootstrap. Verify the standard checksum.
fn supermaster(p: &Progress) -> Result<Vec<u8>> {
    use unarc_rs::uc2::uc2_archive::Uc2Archive;
    let mut out = Cursor::new(vec![0; 29]);
    out.set_position(29);
    let data = ultra::dictionary_stream()?;
    out.write_all(&data)?;
    let mut dir = Vec::new();
    file_record(&mut dir, b"SUPER   DAT", [0; 4], 49152, 0x1e55);
    compress(&mut dir, data.len() as u32, 0);
    location(&mut dir, 29);
    finish(&mut out, dir, p)?;
    out.rewind()?;
    let mut ar = Uc2Archive::new(out).map_err(other)?;
    let item = ar.get_next_entry().map_err(other)?.ok_or(Error::Changed)?;
    let dict = ar.read(&item).map_err(other)?;
    if dict.len() != 49152 || checksum(&dict) != 0x1e55 {
        return Err(Error::Changed);
    }
    Ok(dict)
}

pub(super) fn write(
    out: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    p: &Progress,
) -> Result<()> {
    if entries.is_empty() || entries.len() > 65535 {
        return Err(Error::Limit);
    }
    out.write_all(&[0; 29])?;
    let mut dir = Vec::new();
    let mut total = 0u64;
    for (entry, path) in entries.iter().zip(paths) {
        p.check()?;
        dos::check(entry, Error::Uc2Name)?;
        if entry.name.starts_with(['-', '~'])
            || entry.name.to_ascii_uppercase().starts_with("U$~")
            || entry.name.bytes().any(|c| c.is_ascii_lowercase())
        {
            return Err(Error::Uc2Name(entry.name.clone()));
        }
        if entry.size > 64 << 20 {
            return Err(Error::Limit);
        }
        total += entry.size;
        if total > i32::MAX as u64 {
            return Err(Error::Limit);
        }
        let (base, ext) = entry.name.split_once('.').unwrap_or((&entry.name, ""));
        let mut name = [b' '; 11];
        name[..base.len()].copy_from_slice(base.as_bytes());
        name[8..8 + ext.len()].copy_from_slice(ext.as_bytes());
        let mut src = Vec::with_capacity(entry.size as usize);
        pack::input(path, entry, p)?.read_to_end(&mut src)?;
        if src.len() as u64 != entry.size {
            return Err(Error::Changed);
        }
        let packed = ultra::encode(&src, p)?;
        let offset = out.stream_position()?;
        if offset + packed.len() as u64 > LIMIT as u64 {
            return Err(Error::Limit);
        }
        file_record(
            &mut dir,
            &name,
            dos::timestamp(path)?,
            entry.size as u32,
            checksum(&src),
        );
        compress(&mut dir, packed.len() as u32, 2);
        location(&mut dir, offset as u32);
        out.write_all(&packed)?;
    }
    // UC2 expects a real master record even for dictionary-independent streams.
    let master = ultra::encode(ZERO, p)?;
    dir.push(3);
    for n in [2, 0, total as u32, entries.len() as u32, 512] {
        u32le(&mut dir, n);
    }
    compress(&mut dir, master.len() as u32, 0);
    location(&mut dir, out.stream_position()? as u32);
    out.write_all(&master)?;
    finish(out, dir, p)
}

struct Blob {
    offset: usize,
    packed: usize,
    size: usize,
    method: u16,
    prefix: u32,
}
impl Blob {
    fn parse(info: &[u8], size: usize, end: usize) -> Result<Self> {
        let packed = number(info) as usize;
        let method = word(&info[4..]);
        let prefix = number(&info[6..]);
        let offset = number(&info[14..]) as usize;
        if number(&info[10..]) != 1 || !matches!(method,1..=9|21..=37|40..=47) {
            return Err(Error::Unsupported);
        }
        if offset < 29
            || packed < 2
            || !packed.is_multiple_of(2)
            || offset.checked_add(packed).is_none_or(|e| e > end)
        {
            return Err(Error::Changed);
        }
        if size > LIMIT {
            return Err(Error::Limit);
        }
        Ok(Self {
            offset,
            packed,
            size,
            method,
            prefix,
        })
    }
    fn bytes(
        &self,
        file: &mut File,
        dict: &[u8],
        sum: Option<u16>,
        p: &Progress,
    ) -> Result<Vec<u8>> {
        file.seek(SeekFrom::Start(self.offset as u64))?;
        let mut packed = vec![0; self.packed];
        file.read_exact(&mut packed)?;
        let mut bytes = ultra::decode(&packed, dict, self.size, p)?;
        if bytes.len() != self.size || sum.is_some_and(|s| checksum(&bytes) != s) {
            return Err(Error::Changed);
        }
        let stride = match self.method {
            21..=29 => 1,
            30..=37 => self.method - 29,
            40..=47 => self.method - 39,
            _ => 0,
        } as usize;
        if stride > 0 {
            for i in stride..bytes.len() {
                if i % 65536 == 0 {
                    p.check()?;
                }
                bytes[i] = bytes[i].wrapping_add(bytes[i - stride]);
            }
        }
        Ok(bytes)
    }
}

fn directory(file: &mut File, p: &Progress) -> Result<(Vec<u8>, usize)> {
    let size = file.metadata()?.len();
    if size > LIMIT as u64 {
        return Err(Error::Limit);
    }
    let mut header = [0; 29];
    file.read_exact(&mut header)?;
    if &header[..4] != b"UC2\x1a"
        || header[12] != 0
        || number(&header[13..]) != 1
        || !(200..=202).contains(&word(&header[26..]))
    {
        return Err(Error::Unsupported);
    }
    let length = number(&header[4..]);
    let start = number(&header[17..]) as u64;
    if u64::from(length) + 26 != size
        || number(&header[8..]) != length + MAGIC
        || start < 29
        || start + 25 > size
    {
        return Err(Error::Changed);
    }
    let mut spare = [0; 13];
    file.seek(SeekFrom::End(-13))?;
    file.read_exact(&mut spare)?;
    if spare != header[..13] {
        return Err(Error::Changed);
    }
    file.seek(SeekFrom::Start(start))?;
    let mut info = [0; 10];
    file.read_exact(&mut info)?;
    if !(1..=9).contains(&word(&info[4..])) || number(&info[6..]) != 1 {
        return Err(Error::Unsupported);
    }
    // Original UC2 writes zero in the compressed CDIR length field.
    let n = (size - start - 23) as usize;
    if n > DIR_LIMIT || (number(&info) != 0 && number(&info) as usize != n) {
        return Err(Error::Changed);
    }
    let mut data = vec![0; n];
    file.read_exact(&mut data)?;
    let dir = ultra::decode(&data, ZERO, DIR_LIMIT, p)?;
    if checksum(&dir) != word(&header[21..]) {
        return Err(Error::Changed);
    }
    Ok((dir, start as usize))
}

fn short_name(fcb: &[u8]) -> Result<String> {
    if !fcb.is_ascii() {
        return Err(Error::Unsupported);
    }
    let (base, ext) = fcb.split_at(8);
    let part = |s: &[u8]| String::from_utf8_lossy(s).trim_end_matches(' ').to_owned();
    let mut name = part(base);
    let ext = part(ext);
    if name.is_empty() || name.contains(['.', '/', '\\']) || ext.contains(['.', '/', '\\']) {
        return Err(Error::Unsafe(name));
    }
    if !ext.is_empty() {
        name.push('.');
        name.push_str(&ext);
    }
    portable(&name)
}

pub(super) fn visit(mut file: File, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    p.check()?;
    let (dir, end) = directory(&mut file, p)?;
    let mut rest = dir.as_slice();
    let mut masters = HashMap::new();
    let mut dirs = HashMap::from([(0, String::new())]);
    let mut files = Vec::new();
    let mut ranges = Vec::new();
    let mut paths = 0usize;
    loop {
        p.check()?;
        if files.len() + masters.len() + dirs.len() > MAX_FILES + 1 {
            return Err(Error::Limit);
        }
        let record = match rest.first() {
            Some(1) => 27,
            Some(2) => 47,
            Some(3) => 39,
            Some(4) if rest.len() == 22 => break,
            _ => return Err(Error::Changed),
        };
        let (r, next) = rest.split_at_checked(record).ok_or(Error::Changed)?;
        rest = next;
        if r[0] == 3 {
            let id = number(&r[1..]);
            let mut b = Blob::parse(&r[21..], word(&r[17..]) as usize, end)?;
            if b.prefix == 0xdededede {
                b.prefix = 0;
            }
            if id < 2 || b.size == 0 || b.size > 63000 || b.prefix > 1 {
                return Err(Error::Unsupported);
            }
            ranges.push((b.offset, b.offset + b.packed));
            if masters.insert(id, b).is_some() {
                return Err(Error::Changed);
            }
            continue;
        }
        if r[22] != 0 {
            return Err(Error::Unsupported);
        }
        let parent = dirs.get(&number(&r[1..])).ok_or(Error::Changed)?;
        let part = short_name(&r[10..21])?;
        let name = if parent.is_empty() {
            part
        } else {
            format!("{parent}/{part}")
        };
        paths += name.len();
        if paths > DIR_LIMIT || name.len() > 1024 {
            return Err(Error::Limit);
        }
        if r[0] == 1 {
            let id = number(&r[23..]);
            if dirs.insert(id, name.clone()).is_some() {
                return Err(Error::Changed);
            }
            mode.entry(
                Entry {
                    name,
                    dir: true,
                    size: 0,
                    packed: None,
                    encrypted: false,
                },
                &mut io::empty(),
            )?;
        } else {
            let b = Blob::parse(&r[29..], number(&r[23..]) as usize, end)?;
            ranges.push((b.offset, b.offset + b.packed));
            files.push((name, b, word(&r[27..])));
        }
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|w| w[0].1 > w[1].0) {
        return Err(Error::Changed);
    }
    static BUILTIN: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let mut cache = None;
    for (name, b, sum) in files {
        p.check()?;
        let master = match b.prefix {
            0 | 1 => None,
            id => Some(masters.get(&id).ok_or(Error::Changed)?),
        };
        let entry = Entry {
            name,
            dir: false,
            size: b.size as u64,
            packed: Some(b.packed as u64),
            encrypted: false,
        };
        if !mode.wants(&entry.name)? {
            mode.entry(entry, &mut io::empty())?;
            continue;
        }
        let base = if master.map_or(b.prefix, |m| m.prefix) == 1 {
            ZERO
        } else {
            if BUILTIN.get().is_none() {
                let _ = BUILTIN.set(supermaster(p)?);
            }
            BUILTIN.get().ok_or(Error::Changed)?.as_slice()
        };
        let dict = if let Some(m) = master {
            if !matches!(cache,Some((id,_)) if id==b.prefix) {
                cache = Some((b.prefix, m.bytes(&mut file, base, None, p)?));
            }
            cache.as_ref().ok_or(Error::Changed)?.1.as_slice()
        } else {
            base
        };
        let bytes = b.bytes(&mut file, dict, Some(sum), p)?;
        mode.entry(entry, &mut bytes.as_slice())?;
    }
    Ok(())
}
