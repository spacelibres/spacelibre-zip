//! AppleSingle and AppleDouble (RFC 1740). This module only interprets
//! forks and the embedded real name. Never open a neighbouring data file.
use super::{extended::Mode, *};
use encoding_rs::MACINTOSH;
use std::io::{Seek, SeekFrom};
const SINGLE: u32 = 0x51600;
const DOUBLE: u32 = 0x51607;
const LIMIT: u64 = 0x7fff_ffff;

fn real_name(bytes: &[u8]) -> Result<String> {
    if let Ok(s) = std::str::from_utf8(bytes) {
        if s.contains(['/', '\\']) {
            return Err(Error::Unsafe(s.to_owned()));
        }
        portable(s)
    } else {
        macbinary::name(bytes)
    }
}

pub(super) fn write(
    out: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    double: bool,
    p: &Progress,
) -> Result<()> {
    if entries.iter().any(|e| e.dir || e.name.contains('/')) {
        return Err(Error::FlatOnly);
    }
    if entries.iter().any(|e| e.size > LIMIT) {
        return Err(Error::Limit);
    }
    let (base, items) = match entries {
        [e] if double => (
            e.name.strip_suffix(".rsrc").ok_or(Error::AppleFork)?,
            vec![(2u32, 0)],
        ),
        [e] => (e.name.as_str(), vec![(1, 0)]),
        [a, b] if !double => {
            let (data, resource) = if a.name.len() < b.name.len() {
                (0, 1)
            } else {
                (1, 0)
            };
            let name = entries[data].name.as_str();
            if entries[resource].name.strip_suffix(".rsrc") != Some(name) {
                return Err(Error::AppleFork);
            }
            (name, vec![(2, resource), (1, data)])
        }
        _ => return Err(Error::AppleFork),
    };
    portable(base)?;
    let (name, _, bad) = MACINTOSH.encode(base);
    if bad || name.is_empty() || name.len() > 255 || real_name(&name)? != base {
        return Err(Error::AppleFork);
    }
    let magic = if double { DOUBLE } else { SINGLE };
    let count = items.len() + 1;
    let mut header = vec![0u8; 26];
    header[..4].copy_from_slice(&magic.to_be_bytes());
    header[4..8].copy_from_slice(&0x20000u32.to_be_bytes());
    header[24..26].copy_from_slice(&(count as u16).to_be_bytes());
    let mut offset = (26 + count * 12) as u64;
    let desc = std::iter::once((3u32, name.len() as u64))
        .chain(items.iter().map(|&(id, i)| (id, entries[i].size)));
    for (id, size) in desc {
        header.extend(id.to_be_bytes());
        header.extend((offset as u32).to_be_bytes());
        header.extend((size as u32).to_be_bytes());
        offset += size;
        if offset > u32::MAX as u64 {
            return Err(Error::Limit);
        }
    }
    out.write_all(&header)?;
    out.write_all(&name)?;
    for (_, i) in items {
        p.check()?;
        io::copy(&mut pack::input(&paths[i], &entries[i], p)?, out)?;
    }
    Ok(())
}
fn fallback(path: &Path, double: bool) -> Result<String> {
    if double
        && let Some(name) = path
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|n| n.strip_prefix("._"))
    {
        return portable(name);
    }
    portable(&stem(path))
}
pub(super) fn visit(
    mut file: File,
    path: &Path,
    double: bool,
    p: &Progress,
    mode: &mut Mode<'_>,
) -> Result<()> {
    let size = file.metadata()?.len();
    let mut h = [0u8; 26];
    file.read_exact(&mut h)?;
    let magic = if double { DOUBLE } else { SINGLE };
    let little = h[..4] == magic.to_le_bytes();
    let number = |s: &[u8]| {
        let v = s[..4].try_into().unwrap();
        if little {
            u32::from_le_bytes(v)
        } else {
            u32::from_be_bytes(v)
        }
    };
    if number(&h) != magic || !matches!(number(&h[4..]), 0x10000 | 0x20000) {
        return Err(Error::Changed);
    }
    let n = u16::from_be_bytes([h[24], h[25]]);
    let count = if little { n.swap_bytes() } else { n };
    if count > 4096 {
        return Err(Error::Limit);
    }
    let start = 26 + 12 * u64::from(count);
    let mut ids = HashSet::new();
    let mut spans = vec![];
    let mut name = None;
    let mut forks = [None, None];
    for _ in 0..count {
        p.check()?;
        let mut d = [0u8; 12];
        file.read_exact(&mut d)?;
        let id = number(&d);
        let at = u64::from(number(&d[4..]));
        let len = u64::from(number(&d[8..]));
        if id == 0 || !ids.insert(id) || at < start || at + len > size {
            return Err(Error::Changed);
        }
        if len != 0 {
            spans.push((at, at + len));
        }
        match id {
            1 if double => return Err(Error::Changed),
            1 | 2 => {
                if len > LIMIT {
                    return Err(Error::Limit);
                }
                forks[id as usize - 1] = Some((at, len));
            }
            3 if (1..=255).contains(&len) => name = Some((at, len)),
            3 => return Err(Error::Changed),
            _ => {}
        }
    }
    spans.sort_unstable();
    if spans.windows(2).any(|s| s[1].0 < s[0].1) {
        return Err(Error::Changed);
    }
    if forks == [None, None] {
        return Err(Error::Unsupported);
    }
    let base = if let Some((at, len)) = name {
        file.seek(SeekFrom::Start(at))?;
        let mut bytes = vec![0; len as usize];
        file.read_exact(&mut bytes)?;
        real_name(&bytes)?
    } else {
        fallback(path, double)?
    };
    for (i, fork) in forks.into_iter().enumerate() {
        let Some((at, len)) = fork else {
            continue;
        };
        let name = if i == 0 {
            base.clone()
        } else {
            portable(&format!("{base}.rsrc"))?
        };
        file.seek(SeekFrom::Start(at))?;
        mode.entry(
            Entry {
                name,
                dir: false,
                size: len,
                packed: Some(len),
                encrypted: false,
            },
            &mut (&mut file).take(len),
        )?;
    }
    Ok(())
}
