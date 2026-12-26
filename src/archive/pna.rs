//! PNA 0.0 normal and solid entries. Critical chunks are never silently skipped.
//! Keep ranges only for the current member. CRC covers the four-byte type
//! and payload of *each* chunk, independent of the inner codec.
use super::{extended::Mode, *};
pub(super) mod parts;
use flate2::{Compression, Decompress, FlushDecompress, Status, write::ZlibEncoder};
use std::io::{BufRead, BufWriter, Seek, SeekFrom};

pub(super) const SIGNATURE: &[u8; 8] = b"\x89PNA\r\n\x1a\n";
const NAME_LIMIT: usize = 64 * 1024;
const RANGE_LIMIT: usize = 1_048_576;

fn chunk(out: &mut dyn Write, tag: &[u8; 4], data: &[u8]) -> io::Result<()> {
    let mut hash = crc32fast::Hasher::new();
    hash.update(tag);
    hash.update(data);
    out.write_all(&(data.len() as u32).to_be_bytes())?;
    out.write_all(tag)?;
    out.write_all(data)?;
    out.write_all(&hash.finalize().to_be_bytes())
}

struct DataWriter<'a>(&'a mut dyn Write, &'static [u8; 4]);
impl Write for DataWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        for section in buf.chunks(64 << 10) {
            chunk(self.0, self.1, section)?;
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

pub(super) fn write(
    file: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    p: &Progress,
    solid: bool,
) -> Result<()> {
    let mut out = BufWriter::new(file);
    out.write_all(SIGNATURE)?;
    chunk(&mut out, b"AHED", &[0; 8])?;
    if solid {
        chunk(&mut out, b"SHED", &[0, 0, 1, 0, 0])?;
        let mut z = ZlibEncoder::new(
            BufWriter::with_capacity(64 << 10, DataWriter(&mut out, b"SDAT")),
            Compression::default(),
        );
        members(&mut z, entries, paths, p, true)?;
        z.finish()?.flush()?;
        chunk(&mut out, b"SEND", b"")?;
    } else {
        members(&mut out, entries, paths, p, false)?;
    }
    chunk(&mut out, b"AEND", b"")?;
    out.flush()?;
    Ok(())
}

fn members(
    mut out: &mut dyn Write,
    entries: &[Entry],
    paths: &[PathBuf],
    p: &Progress,
    solid: bool,
) -> Result<()> {
    for (e, path) in entries.iter().zip(paths) {
        p.check()?;
        if e.name.len() > NAME_LIMIT {
            return Err(Error::Limit);
        }
        let mut header = vec![0, 0, u8::from(e.dir), u8::from(!e.dir && !solid), 0, 0];
        header.extend_from_slice(e.name.as_bytes());
        chunk(&mut out, b"FHED", &header)?;
        if !e.dir {
            chunk(&mut out, b"fSIZ", &e.size.to_be_bytes())?;
            let mut src = pack::input(path, e, p)?;
            if solid {
                let mut raw = BufWriter::with_capacity(64 << 10, DataWriter(out, b"FDAT"));
                if io::copy(&mut src, &mut raw)? != e.size {
                    return Err(Error::Changed);
                }
                raw.flush()?;
            } else {
                let mut z = ZlibEncoder::new(
                    BufWriter::with_capacity(64 << 10, DataWriter(out, b"FDAT")),
                    Compression::default(),
                );
                let n = io::copy(&mut src, &mut z)?;
                if n != e.size {
                    return Err(Error::Changed);
                }
                z.finish()?.flush()?;
            }
        }
        chunk(&mut out, b"FEND", b"")?;
    }
    Ok(())
}

struct Chunk {
    tag: [u8; 4],
    offset: u64,
    len: u64,
    meta: Vec<u8>,
}

fn next(input: &mut BufReader<File>, p: &Progress) -> Result<Chunk> {
    p.check()?;
    let mut header = [0; 8];
    input.read_exact(&mut header)?;
    let len = u32::from_be_bytes(header[..4].try_into().unwrap()) as u64;
    let tag: [u8; 4] = header[4..].try_into().unwrap();
    if !header[4..].iter().all(u8::is_ascii_alphabetic) {
        return Err(Error::Changed);
    }
    let offset = input.stream_position()?;
    let mut hash = crc32fast::Hasher::new();
    hash.update(&tag);
    let mut meta = vec![];
    let capture = matches!(&tag, b"AHED" | b"FHED" | b"fSIZ" | b"SHED");
    if capture && len > NAME_LIMIT as u64 + 6 {
        return Err(Error::Limit);
    }
    let mut left = len;
    while left != 0 {
        p.check()?;
        let buf = input.fill_buf()?;
        if buf.is_empty() {
            return Err(Error::Changed);
        }
        let n = buf.len().min(left as usize);
        hash.update(&buf[..n]);
        if capture {
            meta.extend_from_slice(&buf[..n]);
        }
        input.consume(n);
        left -= n as u64;
    }
    let mut crc = [0; 4];
    input.read_exact(&mut crc)?;
    if hash.finalize() != u32::from_be_bytes(crc) {
        return Err(Error::Changed);
    }
    Ok(Chunk {
        tag,
        offset,
        len,
        meta,
    })
}

// Concatenate FDAT payloads without retaining compressed files in memory.
struct Data {
    file: File,
    ranges: std::vec::IntoIter<(u64, u64)>,
    left: u64,
}
impl Read for Data {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        while self.left == 0 {
            let Some((offset, len)) = self.ranges.next() else {
                return Ok(0);
            };
            self.file.seek(SeekFrom::Start(offset))?;
            self.left = len;
        }
        let len = buf.len().min(self.left as usize);
        let n = self.file.read(&mut buf[..len])?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.left -= n as u64;
        Ok(n)
    }
}

// Require the complete zlib end marker, even if decoded length already matches.
struct Zlib {
    src: BufReader<Data>,
    decoder: Decompress,
    done: bool,
}
impl Read for Zlib {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.done || buf.is_empty() {
            return Ok(0);
        }
        loop {
            let input = self.src.fill_buf()?;
            let (i, o) = (self.decoder.total_in(), self.decoder.total_out());
            let status = self
                .decoder
                .decompress(input, buf, FlushDecompress::None)
                .map_err(io::Error::other)?;
            let used = (self.decoder.total_in() - i) as usize;
            let wrote = (self.decoder.total_out() - o) as usize;
            self.src.consume(used);
            if status == Status::StreamEnd {
                if !self.src.fill_buf()?.is_empty() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                self.done = true;
                return Ok(wrote);
            }
            if wrote != 0 {
                return Ok(wrote);
            }
            if used == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
        }
    }
}

fn decode(method: u8, raw: Data) -> Result<Box<dyn Read>> {
    match method {
        0 => Ok(Box::new(raw)),
        1 => Ok(Box::new(Zlib {
            src: BufReader::new(raw),
            decoder: Decompress::new(true),
            done: false,
        })),
        2 | 4 => {
            let codec = extended::codec(if method == 2 { "zstd" } else { "xz" })?;
            Ok(codec.decoder(
                Box::new(stuffr::ReaderSource::new(raw)),
                &stuffr::DecodeOpts {
                    memory_limit: Some(512 << 20),
                    ..Default::default()
                },
            )?)
        }
        _ => Err(Error::Unsupported),
    }
}

fn member(
    header: Vec<u8>,
    input: &mut BufReader<File>,
    p: &Progress,
    mode: &mut Mode<'_>,
) -> Result<()> {
    let Some((&[0, 0, kind @ 0..=1, method @ (0 | 1 | 2 | 4), 0, _], name)) =
        header.split_first_chunk::<6>()
    else {
        return Err(Error::Unsupported);
    };
    let dir = kind == 1;
    let name = std::str::from_utf8(name).map_err(|_| Error::Changed)?;
    let name = portable(if dir {
        name.trim_end_matches('/')
    } else {
        name
    })?;
    let mut size = None;
    let mut ranges = vec![];
    let mut packed = 0u64;
    loop {
        let c = next(input, p)?;
        match &c.tag {
            b"FEND" if c.len == 0 => break,
            b"FDAT" if !dir => {
                packed += c.len;
                if ranges.len() >= RANGE_LIMIT || packed > MAX_BYTES * 2 {
                    return Err(Error::Limit);
                }
                ranges.push((c.offset, c.len));
            }
            b"fSIZ" => {
                if size.is_some() || c.len > 16 {
                    return Err(Error::Changed);
                }
                let mut bytes = [0u8; 16];
                bytes[16 - c.meta.len()..].copy_from_slice(&c.meta);
                let n = u128::from_be_bytes(bytes);
                if n > u128::from(MAX_BYTES) {
                    return Err(Error::Limit);
                }
                size = Some(n as u64);
            }
            b"FDAT" | b"FEND" => return Err(Error::Changed),
            _ if c.tag[0].is_ascii_lowercase() => {}
            _ => return Err(Error::Unsupported),
        }
    }
    if dir && method != 0
        || method == 0 && size.is_some_and(|s| s != packed)
        || method != 0 && packed == 0
    {
        return Err(Error::Changed);
    }
    if method == 0 {
        size = Some(packed)
    }
    let mut e = Entry {
        name,
        dir,
        size: size.unwrap_or(0),
        packed: Some(packed),
        encrypted: false,
    };
    let wanted = mode.wants(&e.name)?;
    if dir || !wanted && (size.is_some() || !matches!(mode, Mode::List(_))) {
        return mode.entry(e, &mut io::empty());
    }
    // try_clone shares the file position. Restore it and discard prefetched
    // bytes before returning to the outer chunk scanner.
    let cursor = input.stream_position()?;
    let mut reader = decode(
        method,
        Data {
            file: input.get_ref().try_clone()?,
            ranges: ranges.into_iter(),
            left: 0,
        },
    )?;
    if !wanted {
        e.size = extended::measure(&mut reader, p)?;
    }
    mode.entry(e, &mut reader)?;
    drop(reader);
    input.seek(SeekFrom::Start(cursor))?;
    Ok(())
}

// SDAT expands to an entry sequence without a second archive envelope.
// A seekable spool permits reusing the normal CRC, name and selection checks.
fn solid(
    header: &[u8],
    input: &mut BufReader<File>,
    p: &Progress,
    mode: &mut Mode<'_>,
    remaining: &mut u64,
) -> Result<()> {
    let &[0, 0, method @ (0 | 1 | 2 | 4), 0, _] = header else {
        return Err(Error::Unsupported);
    };
    let mut ranges = vec![];
    loop {
        let c = next(input, p)?;
        match &c.tag {
            b"SDAT" => {
                if ranges.len() >= RANGE_LIMIT {
                    return Err(Error::Limit);
                }
                ranges.push((c.offset, c.len));
            }
            b"SEND" if c.len == 0 => break,
            _ if c.tag[0].is_ascii_lowercase() => {}
            _ => return Err(Error::Unsupported),
        }
    }
    let cursor = input.stream_position()?;
    let mut reader = decode(
        method,
        Data {
            file: input.get_ref().try_clone()?,
            ranges: ranges.into_iter(),
            left: 0,
        },
    )?;
    let mut file = tempfile::tempfile()?;
    let mut buf = vec![0; 64 << 10];
    loop {
        p.check()?;
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        *remaining = remaining.checked_sub(n as u64).ok_or(Error::Limit)?;
        file.write_all(&buf[..n])?;
    }
    drop(reader);
    input.seek(SeekFrom::Start(cursor))?;
    file.rewind()?;
    let mut inner = BufReader::with_capacity(64 << 10, file);
    let mut found = false;
    while !inner.fill_buf()?.is_empty() {
        let c = next(&mut inner, p)?;
        if &c.tag != b"FHED" {
            return Err(Error::Changed);
        }
        member(c.meta, &mut inner, p, mode)?;
        found = true;
    }
    if !found {
        return Err(Error::Changed);
    }
    Ok(())
}

pub(super) fn visit(file: File, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    let mut input = BufReader::with_capacity(64 << 10, file);
    let mut sig = [0; 8];
    input.read_exact(&mut sig)?;
    if &sig != SIGNATURE {
        return Err(Error::Changed);
    }
    let first = next(&mut input, p)?;
    if &first.tag != b"AHED" || first.meta != [0; 8] {
        return Err(Error::Unsupported);
    }
    let mut remaining = MAX_BYTES + (512 << 20);
    loop {
        let c = next(&mut input, p)?;
        match &c.tag {
            b"FHED" => member(c.meta, &mut input, p, mode)?,
            b"SHED" => solid(&c.meta, &mut input, p, mode, &mut remaining)?,
            b"AEND" if c.len == 0 && input.fill_buf()?.is_empty() => return Ok(()),
            b"AEND" => return Err(Error::Changed),
            _ if c.tag[0].is_ascii_lowercase() => {}
            _ => return Err(Error::Unsupported),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(header: &[u8], data: &[u8], size: Option<u64>) -> Vec<u8> {
        let mut buf = SIGNATURE.to_vec();
        chunk(&mut buf, b"AHED", &[0; 8]).unwrap();
        chunk(&mut buf, b"FHED", header).unwrap();
        if let Some(n) = size {
            chunk(&mut buf, b"fSIZ", &n.to_be_bytes()).unwrap();
        }
        for block in data.chunks(3) {
            chunk(&mut buf, b"FDAT", block).unwrap();
        }
        chunk(&mut buf, b"FEND", b"").unwrap();
        chunk(&mut buf, b"AEND", b"").unwrap();
        buf
    }

    #[test]
    fn missing_size_stream_and_malformed_entries() {
        let t = tempfile::tempdir().unwrap();
        let path = t.path().join("archive.unknown");
        let p = Progress::default();
        let header = b"\0\0\0\x01\0\0file.txt";
        let mut writer = ZlibEncoder::new(Vec::new(), Compression::fast());
        writer.write_all(b"hello").unwrap();
        let compressed = writer.finish().unwrap();
        let valid = fixture(header, &compressed, None);
        fs::write(&path, &valid).unwrap();
        let cat = inspect(&path, "", &p).unwrap();
        assert_eq!(cat.size, 5);
        unpack(&path, &cat, "", &Default::default(), None, &p).unwrap();
        // Every proper prefix must be rejected, including one missing only AEND.
        for len in 0..valid.len() {
            fs::write(&path, &valid[..len]).unwrap();
            assert!(inspect(&path, "", &p).is_err(), "prefix {len}");
        }
        let mut bad_crc = valid.clone();
        let i = bad_crc.windows(4).position(|w| w == b"FDAT").unwrap();
        bad_crc[i + 4] ^= 1;
        let mut trailing = valid.clone();
        trailing.push(0);
        let mut huge = valid;
        huge[8..12].copy_from_slice(&u32::MAX.to_be_bytes());
        for bad in [
            bad_crc,
            trailing,
            huge,
            fixture(b"\0\0\0\0\0\0../escape", b"x", None),
            fixture(b"\0\0\x02\0\0\0link", b"x", None),
            fixture(b"\0\0\0\0\x01\0secret", b"x", None),
            fixture(b"\0\0\0\x03\0\0unknown", b"x", None),
            fixture(b"\0\0\0\0\0\0wrong", b"x", Some(3)),
            fixture(header, &compressed, Some(MAX_BYTES + 1)),
        ] {
            fs::write(&path, bad).unwrap();
            assert!(inspect(&path, "", &p).is_err());
        }
        // Valid outer CRCs cannot substitute for a complete inner stream.
        for body in [
            &compressed[..compressed.len() - 1],
            &[compressed.as_slice(), b"extra"].concat(),
        ] {
            fs::write(&path, fixture(header, body, Some(5))).unwrap();
            let cat = inspect(&path, "", &p).unwrap();
            assert!(unpack(&path, &cat, "", &Default::default(), Some(t.path()), &p).is_err());
            assert!(!t.path().join("archive").exists());
        }
    }
}
