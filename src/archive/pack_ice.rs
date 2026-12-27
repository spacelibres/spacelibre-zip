//! Atari Pack-Ice is unrelated to DOS ICE. The stream is read in reverse.
use super::{extended::Mode, *};
mod decode;
mod encode;
const WRITE_LIMIT: u64 = 32 << 20;
pub(super) fn header(data: &[u8]) -> bool {
    matches!(
        data.get(..4),
        Some(b"ICE!" | b"Ice!" | b"TMM!" | b"TSM!" | b"SHE!")
    )
}

pub(super) fn write(out: &mut File, e: &Entry, path: &Path, p: &Progress) -> Result<()> {
    if e.size > WRITE_LIMIT {
        return Err(Error::Limit);
    }
    let mut raw = vec![0; e.size as usize];
    let mut src = pack::input(path, e, p)?;
    src.read_exact(&mut raw)?;
    if src.read(&mut [0])? != 0 {
        return Err(Error::Changed);
    }
    let data = encode::encode(&raw, p)?;
    out.write_all(b"ICE!")?;
    out.write_all(&((12 + data.len()) as u32).to_be_bytes())?;
    out.write_all(&(e.size as u32).to_be_bytes())?;
    out.write_all(&data)?;
    Ok(())
}

fn expand(data: &[u8], p: &Progress) -> Result<Vec<u8>> {
    fn number(bytes: &[u8]) -> usize {
        u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize
    }
    if data.len() < 8 {
        return Err(Error::Changed);
    }
    let (version, raw, body) =
        if header(data) && data.len() >= 12 && number(&data[4..]) == data.len() {
            let version = if &data[..4] == b"ICE!" { 2 } else { 1 };
            (version, number(&data[8..]), &data[12..])
        } else if data.ends_with(b"Ice!") {
            let at = data.len() - 8;
            (0, number(&data[at..]), &data[..at])
        } else {
            return Err(Error::Changed);
        };
    if raw == 0 || body.is_empty() {
        return Err(Error::Changed);
    }
    if raw as u64 > dos::LIMIT {
        return Err(Error::Limit);
    }
    match version {
        2 => decode::expand(body, raw, version, 8, p),
        // Some releases kept the word-stream signature after switching
        // to byte groups. Retry only a parse error, never cancellation.
        1 => match decode::expand(body, raw, version, 32, p) {
            Err(Error::Changed) => decode::expand(body, raw, version, 8, p),
            result => result,
        },
        _ => decode::expand(body, raw, version, 32, p),
    }
}

pub(super) fn visit(mut file: File, path: &Path, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    p.check()?;
    let len = file.metadata()?.len();
    if len > dos::LIMIT {
        return Err(Error::Limit);
    }
    let mut data = vec![0; len as usize];
    for block in data.chunks_mut(65536) {
        p.check()?;
        file.read_exact(block)?;
    }
    let bytes = expand(&data, p)?;
    mode.entry(
        Entry {
            name: portable(&stem(path))?,
            dir: false,
            size: bytes.len() as u64,
            packed: Some(len),
            encrypted: false,
        },
        &mut bytes.as_slice(),
    )
}
