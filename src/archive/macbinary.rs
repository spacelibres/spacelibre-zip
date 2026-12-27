//! MacBinary I / II / III. Only regular files are exposed. Finder metadata is
//! never interpreted as a filesystem path.
use super::{extended::Mode, *};
use encoding_rs::MACINTOSH;
use std::io::{Seek, SeekFrom};

pub(super) fn crc(bytes: &[u8]) -> u16 {
    let mut n = 0u16;
    for &b in bytes {
        n ^= (b as u16) << 8;
        for _ in 0..8 {
            n = if n & 0x8000 != 0 {
                (n << 1) ^ 0x1021
            } else {
                n << 1
            };
        }
    }
    n
}
pub(super) fn name(raw: &[u8]) -> Result<String> {
    let text = MACINTOSH.decode_without_bom_handling(raw).0;
    if text.contains(['/', '\\']) {
        return Err(Error::Unsafe(text.into_owned()));
    }
    portable(&text)
}
// Never discover companion files on disk. A length of zero signals an
// absent resource fork in MacBinary and BinHex, unlike AppleSingle.
pub(super) fn pair(entries: &[Entry], allow_empty: bool) -> Result<(usize, Option<usize>)> {
    if entries.iter().any(|e| e.dir || e.name.contains('/')) {
        return Err(Error::FlatOnly);
    }
    let (data, resource) = match entries {
        [_] => return Ok((0, None)),
        [a, b] if a.name.len() < b.name.len() => (0, 1),
        [_, _] => (1, 0),
        _ => return Err(Error::MacFork),
    };
    if entries[resource].name.strip_suffix(".rsrc") != Some(entries[data].name.as_str())
        || (!allow_empty && entries[resource].size == 0)
    {
        return Err(Error::MacFork);
    }
    Ok((data, Some(resource)))
}
pub(super) fn write(
    out: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    p: &Progress,
) -> Result<()> {
    let (data, resource) = pair(entries, false)?;
    let e = &entries[data];
    let (encoded, _, bad) = MACINTOSH.encode(&e.name);
    if bad || encoded.is_empty() || encoded.len() > 31 {
        return Err(Error::MacName(e.name.clone()));
    }
    if entries.iter().any(|e| e.size > i32::MAX as u64) {
        return Err(Error::Limit);
    }
    let mut h = [0u8; 128];
    h[1] = encoded.len() as u8;
    h[2..2 + encoded.len()].copy_from_slice(&encoded);
    h[65..73].copy_from_slice(b"????????");
    h[83..87].copy_from_slice(&(e.size as u32).to_be_bytes());
    if let Some(i) = resource {
        h[87..91].copy_from_slice(&(entries[i].size as u32).to_be_bytes());
    }
    h[102..106].copy_from_slice(b"mBIN");
    h[122] = 130;
    h[123] = 129;
    let sum = crc(&h[..124]);
    h[124..126].copy_from_slice(&sum.to_be_bytes());
    out.write_all(&h)?;
    for i in std::iter::once(data).chain(resource) {
        p.check()?;
        let n = io::copy(&mut pack::input(&paths[i], &entries[i], p)?, out)?;
        if n != entries[i].size {
            return Err(Error::Changed);
        }
        out.write_all(&[0; 128][..(n.next_multiple_of(128) - n) as usize])?;
    }
    Ok(())
}
struct Header {
    name: String,
    data: u64,
    resource: u64,
}
fn header(file: &mut File) -> Result<Header> {
    let mut h = [0; 128];
    file.read_exact(&mut h)?;
    if h[0] != 0 || !(1..=63).contains(&h[1]) || h[74] != 0 || h[82] != 0 {
        return Err(Error::Changed);
    }
    let version = h[122];
    match version {
        0 if h[123..126] == [0; 3] && &h[102..106] != b"mBIN" => {}
        129 | 130 if h[123] <= 130 => {
            if version == 130 && &h[102..106] != b"mBIN"
                || crc(&h[..124]) != u16::from_be_bytes([h[124], h[125]])
            {
                return Err(Error::Changed);
            }
        }
        _ => return Err(Error::Unsupported),
    }
    if h[120..122] != [0; 2] || h[99..101] != [0; 2] {
        return Err(Error::Unsupported);
    }
    let name = name(&h[2..2 + h[1] as usize])?;
    let data = u32::from_be_bytes(h[83..87].try_into().unwrap()) as u64;
    let resource = u32::from_be_bytes(h[87..91].try_into().unwrap()) as u64;
    if data > i32::MAX as u64 || resource > i32::MAX as u64 {
        return Err(Error::Limit);
    }
    let end = 128
        + if resource > 0 {
            data.next_multiple_of(128) + resource
        } else {
            data
        };
    let len = file.metadata()?.len();
    if len != end && len != end.next_multiple_of(128) {
        return Err(Error::Changed);
    }
    Ok(Header {
        name,
        data,
        resource,
    })
}

pub(super) fn visit(mut file: File, mode: &mut Mode<'_>) -> Result<()> {
    let h = header(&mut file)?;
    for (offset, size, name) in [
        (128, h.data, h.name.clone()),
        (
            128 + h.data.next_multiple_of(128),
            h.resource,
            format!("{}.rsrc", h.name),
        ),
    ] {
        if size == 0 && name != h.name {
            continue;
        }
        file.seek(SeekFrom::Start(offset))?;
        mode.entry(
            Entry {
                name,
                size,
                packed: Some(size),
                dir: false,
                encrypted: false,
            },
            &mut (&mut file).take(size),
        )?;
    }
    Ok(())
}

pub(super) fn data_only(file: &mut File) -> Result<u64> {
    let h = header(file)?;
    if h.resource != 0 || h.data < 8 {
        return Err(Error::Unsupported);
    }
    Ok(h.data)
}

pub(super) fn unwrap_sit(mut file: File, p: &Progress) -> Result<File> {
    let h = header(&mut file)?;
    if h.resource != 0 || h.data < 22 || !h.name.to_ascii_lowercase().ends_with(".sit") {
        return Err(Error::Unsupported);
    }
    let mut tmp = tempfile::tempfile()?;
    volumes::transfer(&mut file.take(h.data), &mut tmp, p)?;
    if tmp.metadata()?.len() != h.data {
        return Err(Error::Changed);
    }
    tmp.rewind()?;
    Ok(tmp)
}

#[test]
fn two_forks_and_crc() {
    assert_eq!(crc(b"123456789"), 0x31c3);
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("document.macbin");
    let mut h = [0; 128];
    h[1] = 3;
    h[2..5].copy_from_slice(b"doc");
    h[86] = 4;
    h[90] = 3;
    h[122] = 129;
    h[123] = 129;
    let sum = crc(&h[..124]);
    h[124..126].copy_from_slice(&sum.to_be_bytes());
    let mut bytes = h.to_vec();
    bytes.extend(b"data");
    bytes.resize(256, 0);
    bytes.extend(b"res");
    fs::write(&path, &bytes).unwrap();
    let p = Progress::default();
    let cat = inspect(&path, "", &p).unwrap();
    let out = unpack(&path, &cat, "", &Default::default(), Some(temp.path()), &p)
        .unwrap()
        .unwrap();
    assert_eq!(fs::read(out.join("doc")).unwrap(), b"data");
    assert_eq!(fs::read(out.join("doc.rsrc")).unwrap(), b"res");
    fs::write(&path, &bytes[..258]).unwrap();
    assert!(inspect(&path, "", &p).is_err());
    bytes[4] ^= 1;
    fs::write(&path, &bytes).unwrap();
    assert!(inspect(&path, "", &p).is_err());
}
