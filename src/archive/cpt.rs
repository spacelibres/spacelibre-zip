//! Compact Pro, single volume. The trailing catalog and each file (resource
//! first, then data) use uncomplemented IEEE CRC-32. Never infer type from
//! the one-byte signature alone.
use super::{extended::Mode, *};
use encoding_rs::MACINTOSH;
use std::io::{Seek, SeekFrom};
mod codec;

const FILE_LIMIT: usize = 64 << 20;
const LIMIT: u64 = 256 << 20;
const PATH_LIMIT: usize = 8 << 20;

fn take<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (a, b) = input.split_at_checked(n).ok_or(Error::Changed)?;
    *input = b;
    Ok(a)
}
fn u32be(v: &[u8]) -> u32 {
    u32::from_be_bytes(v[..4].try_into().unwrap())
}
fn short(input: &mut &[u8]) -> Result<usize> {
    Ok(u16::from_be_bytes(take(input, 2)?.try_into().unwrap()) as usize)
}

pub(super) fn visit(mut file: File, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    let mut h = [0; 8];
    file.read_exact(&mut h)?;
    let (base, len) = if h[0] == 0 {
        file.rewind()?;
        let n = macbinary::data_only(&mut file)?;
        file.read_exact(&mut h)?;
        (128, n)
    } else {
        (0, file.metadata()?.len())
    };
    if h[..2] != [1, 1] {
        return Err(Error::Unsupported);
    }
    let catalog = u64::from(u32be(&h[4..]));
    if catalog < 8 || catalog + 7 > len {
        return Err(Error::Changed);
    }
    if len > LIMIT || len - catalog > 12 << 20 {
        return Err(Error::Limit);
    }
    file.seek(SeekFrom::Start(base + catalog))?;
    let mut raw = vec![0; (len - catalog) as usize];
    file.read_exact(&mut raw)?;
    let mut input = &raw[4..];
    if !crc32fast::hash(input) != u32be(&raw) {
        return Err(Error::Changed);
    }
    let count = short(&mut input)?;
    let comment = take(&mut input, 1)?[0];
    take(&mut input, comment as usize)?;
    let mut parents: Vec<(usize, String)> = Vec::new();
    let mut spans = Vec::new();
    let mut path_bytes = 0usize;
    let mut total = 0u64;
    for index in 0..count {
        p.check()?;
        while parents.last().is_some_and(|(end, _)| *end == index) {
            parents.pop();
        }
        let tag = take(&mut input, 1)?[0];
        let component = macbinary::name(take(&mut input, (tag & 127) as usize)?)?;
        let name = if let Some((_, parent)) = parents.last() {
            portable(&format!("{parent}/{component}"))?
        } else {
            component
        };
        path_bytes += name.len();
        if path_bytes > PATH_LIMIT {
            return Err(Error::Limit);
        }
        if tag & 128 != 0 {
            let end = index + 1 + short(&mut input)?;
            if end > parents.last().map_or(count, |(limit, _)| *limit) {
                return Err(Error::Changed);
            }
            parents.push((end, name.clone()));
            mode.entry(
                Entry {
                    name,
                    dir: true,
                    size: 0,
                    packed: Some(0),
                    encrypted: false,
                },
                &mut io::empty(),
            )?;
            continue;
        }
        let d = take(&mut input, 45)?;
        let flags = u16::from_be_bytes([d[27], d[28]]);
        if d[0] != 1 || flags & !6 != 0 {
            return Err(Error::Unsupported);
        }
        let start = u64::from(u32be(&d[1..]));
        let sizes = [u32be(&d[29..]) as usize, u32be(&d[33..]) as usize];
        let packed = [u32be(&d[37..]) as usize, u32be(&d[41..]) as usize];
        let end = start + packed[0] as u64 + packed[1] as u64;
        if start < 8 || end > catalog {
            return Err(Error::Changed);
        }
        if end > start {
            spans.push((start, end));
        }
        total += sizes[0] as u64 + sizes[1] as u64;
        if total > LIMIT
            || sizes[0] as u64 + sizes[1] as u64 > FILE_LIMIT as u64
            || end - start > 2 * FILE_LIMIT as u64
        {
            return Err(Error::Limit);
        }
        let names = [format!("{name}.rsrc"), name];
        let present = [sizes[0] > 0, sizes[1] > 0 || sizes[0] == 0];
        let wanted =
            (present[0] && mode.wants(&names[0])?) || (present[1] && mode.wants(&names[1])?);
        let mut hash = crc32fast::Hasher::new();
        if wanted {
            file.seek(SeekFrom::Start(base + start))?;
        }
        for i in 0..2 {
            if (sizes[i] == 0) != (packed[i] == 0) {
                return Err(Error::Changed);
            }
            if !present[i] {
                continue;
            }
            let mut plain = Vec::new();
            if wanted {
                let mut src = vec![0; packed[i]];
                file.read_exact(&mut src)?;
                plain = codec::decode(&src, sizes[i], flags & (2 << i) != 0, p)?;
                hash.update(&plain);
            }
            mode.entry(
                Entry {
                    name: names[i].clone(),
                    dir: false,
                    size: sizes[i] as u64,
                    packed: Some(packed[i] as u64),
                    encrypted: false,
                },
                &mut plain.as_slice(),
            )?;
        }
        if (wanted || sizes == [0, 0]) && !hash.finalize() != u32be(&d[23..]) {
            return Err(Error::Changed);
        }
    }
    spans.sort_unstable();
    if !input.is_empty() || spans.windows(2).any(|w| w[0].1 > w[1].0) {
        return Err(Error::Changed);
    }
    Ok(())
}

mod writer;
pub(super) use writer::write;

fn finish(out: &mut File, catalog: &[u8]) -> Result<()> {
    let at = out.stream_position()?;
    if at + 4 + catalog.len() as u64 > LIMIT {
        return Err(Error::Limit);
    }
    out.write_all(&(!crc32fast::hash(catalog)).to_be_bytes())?;
    out.write_all(catalog)?;
    out.seek(SeekFrom::Start(4))?;
    out.write_all(&(at as u32).to_be_bytes())?;
    out.seek(SeekFrom::End(0))?;
    Ok(())
}
