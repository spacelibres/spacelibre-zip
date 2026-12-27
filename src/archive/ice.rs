//! DOS ICE is a single raw LH1 stream with a four-byte little-endian size.
//! It has no file name, checksum or magic and is unrelated to Atari Pack-Ice.
use super::{extended::Mode, *};

pub(super) fn write(out: &mut File, e: &Entry, path: &Path, p: &Progress) -> Result<()> {
    if e.size > dos::LIMIT {
        return Err(Error::Limit);
    }
    let input = pack::input(path, e, p)?;
    out.write_all(&(e.size as u32).to_le_bytes())?;
    lzhuf::encode_stream(input, e.size as usize, out, p)
}

struct Reader {
    decoder: lzhuf::Decoder<io::Take<BufReader<File>>>,
    remaining: usize,
}
impl Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = buf.len().min(self.remaining);
        self.decoder
            .fill(&mut buf[..n])
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "ICE: truncated LH1 stream"))?;
        self.remaining -= n;
        Ok(n)
    }
}
pub(super) fn visit(mut file: File, path: &Path, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    let packed = file
        .metadata()?
        .len()
        .checked_sub(4)
        .ok_or(Error::Changed)?;
    let mut raw = [0; 4];
    file.read_exact(&mut raw)?;
    let size = u64::from(u32::from_le_bytes(raw));
    if size > dos::LIMIT {
        return Err(Error::Limit);
    }
    let mut input = Reader {
        decoder: lzhuf::Decoder::new(BufReader::new(file).take(packed)),
        remaining: size as usize,
    };
    let e = Entry {
        name: portable(&stem(path))?,
        dir: false,
        size,
        packed: Some(packed),
        encrypted: false,
    };
    if !mode.wants(&e.name)? {
        // No signature or independent index. Validate the stream before
        // presenting an entry, even when only listing a file by extension.
        let mut buf = [0; 65536];
        while input.remaining > 0 {
            p.check()?;
            if input.read(&mut buf)? == 0 {
                return Err(Error::Changed);
            }
        }
    }
    mode.entry(e, &mut input)?;
    if input.remaining != 0 || !input.decoder.finished() || input.decoder.source().limit() != 0 {
        return Err(Error::Changed);
    }
    Ok(())
}
