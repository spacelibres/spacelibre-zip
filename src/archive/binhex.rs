//! BinHex 4.0. One continuous RLE90 and six-bit stream covers the header
//! and both forks. Each section ends in an independent big-endian CRC.
use super::{extended::Mode, *};
use std::io::{BufRead, BufWriter};
const ALPHABET: &[u8; 64] = b"!\"#$%&'()*+,-012345689@ABCDEFGHIJKLMNPQRSTUVXYZ[`abcdefhijklmpqr";
const MARKER: &[u8] = b"(This file must be converted with BinHex 4.0)";
const LIMIT: usize = 64 << 20;

#[test]
fn crc_protects_each_section() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("check.hqx");
    let p = Progress::default();
    let mut h = b"\x01a\0TEXT????\0\0".to_vec();
    h.extend(4u32.to_be_bytes());
    h.extend(3u32.to_be_bytes());
    let mut raw = vec![];
    let mut starts = vec![];
    for s in [h.as_slice(), b"data", b"res"] {
        starts.push(raw.len());
        raw.extend(s);
        raw.extend(macbinary::crc(s).to_be_bytes());
    }
    encode(&mut File::create(&path).unwrap(), &raw, &p).unwrap();
    let cat = inspect(&path, "", &p).unwrap();
    assert_eq!(cat.size, 7);
    for at in [starts[0] + 1, starts[1], starts[2]] {
        let mut bad = raw.clone();
        bad[at] ^= 1;
        encode(&mut File::create(&path).unwrap(), &bad, &p).unwrap();
        assert!(inspect(&path, "", &p).is_err());
    }
}

fn encode(out: &mut impl Write, bytes: &[u8], p: &Progress) -> Result<()> {
    out.write_all(MARKER)?;
    out.write_all(b"\r\n\r\n:")?;
    let (mut acc, mut bits, mut col) = (0u16, 0, 1);
    let mut put = |code: usize| -> io::Result<()> {
        if col == 64 {
            out.write_all(b"\r\n")?;
            col = 0;
        }
        out.write_all(&[ALPHABET[code & 63]])?;
        col += 1;
        Ok(())
    };
    for block in bytes.chunks(65536) {
        p.check()?;
        for b in sit::rle(block, usize::MAX, p)?.ok_or(Error::Changed)? {
            acc = (acc << 8) | u16::from(b);
            bits += 8;
            while bits >= 6 {
                bits -= 6;
                put((acc >> bits) as usize)?;
            }
        }
    }
    if bits != 0 {
        put((acc << (6 - bits)) as usize)?;
    }
    if col == 64 {
        out.write_all(b"\r\n")?;
    }
    out.write_all(b":\r\n")?;
    out.flush()?;
    Ok(())
}

pub(super) fn write(
    out: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    p: &Progress,
) -> Result<()> {
    let (data, resource) = macbinary::pair(entries, false)?;
    let e = &entries[data];
    let (encoded, _, bad) = encoding_rs::MACINTOSH.encode(&e.name);
    if bad || encoded.is_empty() || encoded.len() > 31 {
        return Err(Error::MacName(e.name.clone()));
    }
    let res_size = resource.map_or(0, |i| entries[i].size);
    let total = e.size.checked_add(res_size).ok_or(Error::Limit)?;
    if total > LIMIT as u64 {
        return Err(Error::Limit);
    }
    let mut bytes = Vec::with_capacity(total as usize + 64);
    bytes.push(encoded.len() as u8);
    bytes.extend_from_slice(&encoded);
    bytes.extend(b"\0????????\0\0");
    bytes.extend((e.size as u32).to_be_bytes());
    bytes.extend((res_size as u32).to_be_bytes());
    bytes.extend(macbinary::crc(&bytes).to_be_bytes());
    for fork in [Some(data), resource] {
        p.check()?;
        let start = bytes.len();
        if let Some(i) = fork {
            bytes.resize(start + entries[i].size as usize, 0);
            pack::input(&paths[i], &entries[i], p)?.read_exact(&mut bytes[start..])?;
        }
        bytes.extend(macbinary::crc(&bytes[start..]).to_be_bytes());
    }
    encode(&mut BufWriter::new(out), &bytes, p)
}

fn decode(file: File, p: &Progress) -> Result<Vec<u8>> {
    if file.metadata()?.len() > 192 << 20 {
        return Err(Error::Limit);
    }
    let mut src = BufReader::new(file);
    let mut line = vec![];
    let mut preamble = 0;
    let mut marker = false;
    loop {
        line.clear();
        let read = (&mut src).take(65537).read_until(b':', &mut line)?;
        preamble += read;
        if preamble > 65536 || line.last() != Some(&b':') {
            return Err(Error::Changed);
        }
        if line.windows(MARKER.len()).any(|w| w == MARKER) {
            marker = true
        }
        if marker || line[..read - 1].iter().all(u8::is_ascii_whitespace) {
            break;
        }
    }
    let mut codes = [255u8; 256];
    for (i, b) in ALPHABET.iter().enumerate() {
        codes[*b as usize] = i as u8;
    }
    let mut bytes = Vec::new();
    let (mut acc, mut bits) = (0u16, 0);
    let mut escape = false;
    let mut done = false;
    loop {
        p.check()?;
        let buf = src.fill_buf()?;
        if buf.is_empty() {
            break;
        }
        for &c in buf {
            if c.is_ascii_whitespace() {
                continue;
            }
            if done {
                return Err(Error::Changed);
            }
            if c == b':' {
                done = true;
                continue;
            }
            let code = codes[c as usize];
            if code == 255 {
                return Err(Error::Changed);
            }
            acc = (acc << 6) | u16::from(code);
            bits += 6;
            if bits < 8 {
                continue;
            }
            bits -= 8;
            let b = (acc >> bits) as u8;
            if escape {
                escape = false;
                if b == 0 {
                    bytes.push(0x90)
                } else {
                    let last = *bytes.last().ok_or(Error::Changed)?;
                    bytes.resize(bytes.len() + usize::from(b) - 1, last)
                }
            } else if b == 0x90 {
                escape = true
            } else {
                bytes.push(b)
            }
            if bytes.len() > LIMIT + 128 {
                return Err(Error::Limit);
            }
        }
        let consumed = buf.len();
        src.consume(consumed);
    }
    if !done || escape || bits == 6 || acc & ((1 << bits) - 1) != 0 {
        return Err(Error::Changed);
    }
    Ok(bytes)
}
fn section<'a>(input: &mut &'a [u8], len: usize) -> Result<&'a [u8]> {
    let bytes = input.split_off(..len).ok_or(Error::Changed)?;
    let sum = input.split_off(..2).ok_or(Error::Changed)?;
    if macbinary::crc(bytes).to_be_bytes() != sum {
        return Err(Error::Changed);
    }
    Ok(bytes)
}
pub(super) fn visit(file: File, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    let raw = decode(file, p)?;
    let mut input = raw.as_slice();
    let n = usize::from(*input.first().ok_or(Error::Changed)?);
    if !(1..=63).contains(&n) {
        return Err(Error::Changed);
    }
    let head = section(&mut input, n + 20)?;
    if head[n + 1] != 0 {
        return Err(Error::Unsupported);
    }
    let name = macbinary::name(&head[1..=n])?;
    let size = |at: usize| u32::from_be_bytes(head[at..at + 4].try_into().unwrap()) as usize;
    if size(n + 12) as u64 + size(n + 16) as u64 > LIMIT as u64 {
        return Err(Error::Limit);
    }
    let data = section(&mut input, size(n + 12))?;
    let resource = section(&mut input, size(n + 16))?;
    if !input.is_empty() {
        return Err(Error::Changed);
    }
    for (mut fork, suffix) in [(data, ""), (resource, ".rsrc")] {
        if !suffix.is_empty() && fork.is_empty() {
            continue;
        }
        mode.entry(
            Entry {
                name: format!("{name}{suffix}"),
                dir: false,
                size: fork.len() as u64,
                packed: None,
                encrypted: false,
            },
            &mut fork,
        )?;
    }
    Ok(())
}
