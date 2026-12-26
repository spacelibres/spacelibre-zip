//! Standalone Squeeze. The compressed stream contains no decoded length.
//! Count and check on listing, stage extraction only after validating the name.
use super::{
    extended::Mode,
    squeeze::{Tree, pack_runs},
    *,
};
use std::io::{BufRead, BufWriter, Seek};

const SQ: u16 = 0xff76;
const SQ2: u16 = 0xfffa;
const EOF: i16 = -257;
const MEMORY: usize = 4 << 20;

pub(super) fn write(out: &mut File, e: &Entry, path: &Path, p: &Progress) -> Result<()> {
    dos::check(e, Error::SqName)?;
    let mut src = pack::input(path, e, p)?;
    let mut copy = tempfile::spooled_tempfile(MEMORY);
    let mut sum = 0u16;
    let mut buf = Vec::new();
    let mut freq = [0; 257];
    dos::blocks(&mut src, e.size, p, |raw| {
        copy.write_all(raw)?;
        for &byte in raw {
            sum = sum.wrapping_add(byte.into());
        }
        pack_runs(raw, &mut buf);
        for &b in &buf {
            freq[b as usize] += 1;
        }
        Ok(())
    })?;
    let mut dst = BufWriter::new(out);
    dst.write_all(&SQ.to_le_bytes())?;
    dst.write_all(&sum.to_le_bytes())?;
    dst.write_all(e.name.as_bytes())?;
    dst.write_all(&[0])?;
    copy.rewind()?;
    Tree::build(freq).encode(&mut dst, &mut copy, e.size, p)?;
    dst.flush()?;
    Ok(())
}

fn word(src: &mut impl Read) -> Result<u16> {
    let mut b = [0; 2];
    src.read_exact(&mut b)?;
    Ok(u16::from_le_bytes(b))
}

fn string(src: &mut impl BufRead, limit: u64) -> Result<String> {
    let mut bytes = Vec::new();
    src.take(limit + 1).read_until(0, &mut bytes)?;
    if bytes.pop() != Some(0) {
        return Err(Error::Changed);
    }
    Ok(bytes.into_iter().map(char::from).collect())
}

fn header(src: &mut impl BufRead, magic: u16) -> Result<(String, u16)> {
    match magic {
        SQ => {
            let checksum = word(src)?;
            Ok((string(src, 4096)?, checksum))
        }
        SQ2 => {
            // Layout observed in the SQ2 sample. No interpretation of
            // platform-specific date and attribute bytes.
            let name = string(src, 4096)?;
            let _date = string(src, 128)?;
            let mut meta = [0; 8];
            src.read_exact(&mut meta)?;
            Ok((name, u16::from_le_bytes([meta[2], meta[3]])))
        }
        _ => Err(Error::Unsupported),
    }
}

fn tree(src: &mut impl Read) -> Result<Vec<[i16; 2]>> {
    let n = usize::from(word(src)?);
    if n > 256 {
        return Err(Error::Changed);
    }
    if n == 0 {
        return Ok(Vec::new());
    }
    let mut nodes = Vec::with_capacity(n);
    for _ in 0..n {
        nodes.push([word(src)? as i16, word(src)? as i16]);
    }

    // Validate every branch before decoding any payload. Reject cycles,
    // multiple parents, unused records and duplicate or missing stop symbols.
    let mut stack = vec![0usize];
    let mut visited = [false; 256];
    let mut leaves = [false; 257];
    while let Some(i) = stack.pop() {
        if i >= n || std::mem::replace(&mut visited[i], true) {
            return Err(Error::Changed);
        }
        for child in nodes[i] {
            if child >= 0 {
                stack.push(child as usize);
            } else if child < EOF || std::mem::replace(&mut leaves[(-1 - child) as usize], true) {
                return Err(Error::Changed);
            }
        }
    }
    if !leaves[256] || visited[..n].contains(&false) {
        return Err(Error::Changed);
    }
    Ok(nodes)
}

#[derive(Default)]
struct Runs {
    last: Option<u8>,
    escape: bool,
    size: u64,
    checksum: u16,
}
impl Runs {
    fn push(&mut self, byte: u8, dst: &mut impl Write) -> Result<()> {
        let (b, n) = if self.escape {
            self.escape = false;
            if byte == 0 {
                (0x90, 1)
            } else {
                (self.last.ok_or(Error::Changed)?, byte - 1)
            }
        } else if byte == 0x90 {
            self.escape = true;
            return Ok(());
        } else {
            (byte, 1)
        };
        self.last = Some(b);
        self.size += u64::from(n);
        if self.size > dos::LIMIT {
            return Err(Error::Limit);
        }
        self.checksum = self.checksum.wrapping_add(u16::from(b) * u16::from(n));
        if n == 1 {
            dst.write_all(&[b])?;
        } else {
            dst.write_all(&[b; 254][..usize::from(n)])?;
        }
        Ok(())
    }
}

fn decode(
    src: &mut impl BufRead,
    dst: &mut impl Write,
    packed: u64,
    magic: u16,
    expected: u16,
    p: &Progress,
) -> Result<u64> {
    let nodes = tree(src)?;
    let mut runs = Runs::default();
    let mut node = 0usize;
    if !nodes.is_empty() {
        'data: loop {
            p.check()?;
            let buf = src.fill_buf()?;
            if buf.is_empty() {
                return Err(Error::Changed);
            }
            for (i, &byte) in buf.iter().enumerate() {
                for shift in 0..8 {
                    let child = nodes[node][usize::from((byte >> shift) & 1)];
                    if child == EOF {
                        src.consume(i + 1);
                        break 'data;
                    }
                    if child < 0 {
                        runs.push((-1 - child) as u8, dst)?;
                        node = 0;
                    } else {
                        node = child as usize;
                    }
                }
            }
            let n = buf.len();
            src.consume(n);
        }
    }
    if runs.escape || runs.checksum != expected {
        return Err(Error::Changed);
    }
    // NSQ appends a separately checksummed DOS date and time after EOF.
    let mut trailer = Vec::new();
    src.take(8 + 128).read_to_end(&mut trailer)?;
    let mut pad = trailer.as_slice();
    if magic == SQ && pad.starts_with(&[0x77, 0xff]) {
        if pad.len() < 8 {
            return Err(Error::Changed);
        }
        let mut words = pad;
        let sum = word(&mut words)?
            .wrapping_add(word(&mut words)?)
            .wrapping_add(word(&mut words)?);
        if word(&mut words)? != sum {
            return Err(Error::Changed);
        }
        pad = words;
    }
    // CP/M files may end on a 128-byte record boundary. SQ2 also
    // permits a single 0x1a without rounding up to a complete record.
    if !pad.is_empty()
        && !(magic == SQ2 && pad == [0x1a])
        && (!packed.is_multiple_of(128)
            || pad.len() >= 128
            || !(pad.iter().all(|&b| b == 0) || pad.iter().all(|&b| b == 0x1a)))
    {
        return Err(Error::Changed);
    }
    dst.flush()?;
    Ok(runs.size)
}

pub(super) fn visit(file: File, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    let packed = file.metadata()?.len();
    // Two RLE bytes per escaped marker, at most 16 bits per output code,
    // plus room for the name and the tree.
    if packed > 4 * dos::LIMIT + 8192 {
        return Err(Error::Limit);
    }
    let mut src = BufReader::new(file);
    let magic = word(&mut src)?;
    let (raw, sum) = header(&mut src, magic)?;
    let name = portable(&raw)?;
    let mut copy = tempfile::spooled_tempfile(MEMORY);
    let size = if mode.wants(&name)? {
        let n = decode(
            &mut src,
            &mut BufWriter::new(&mut copy),
            packed,
            magic,
            sum,
            p,
        )?;
        copy.rewind()?;
        n
    } else {
        decode(&mut src, &mut io::sink(), packed, magic, sum, p)?
    };
    mode.entry(
        Entry {
            name,
            size,
            packed: Some(packed),
            dir: false,
            encrypted: false,
        },
        &mut copy,
    )
}

#[test]
fn run_limit_is_checked_before_expansion() {
    let mut runs = Runs {
        last: Some(7),
        escape: true,
        size: dos::LIMIT - 254,
        checksum: 0,
    };
    let mut out = Vec::new();
    runs.push(255, &mut out).unwrap();
    assert_eq!(runs.size, dos::LIMIT);
    assert!(matches!(runs.push(1, &mut out), Err(Error::Limit)));
    assert_eq!(out, vec![7; 254]);
}
