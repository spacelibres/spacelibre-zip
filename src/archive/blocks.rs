//! Stream framed block codecs through bounded OS pipes. A closed consumer
//! wakes the producer on errors or cancellation; join both before publishing.
use super::{
    extended::{Mode, other},
    *,
};
use bzip3_rs::{BlockSize, Jobs, stream};
use lzo1x::lzop;
use std::{io::BufWriter, thread};
pub(super) fn handles(id: &str) -> bool {
    matches!(id, "lzop" | "lzf" | "lzfse" | "bzip3")
}

fn encode(id: &str, mut input: impl Read, out: &mut File) -> Result<()> {
    let mut w = BufWriter::new(out);
    match id {
        "lzop" => {
            lzop::compress(&mut input, &mut w, &lzop::Header::new(b"", 0o100644, 0, 3))
                .map_err(other)?;
        }
        "lzf" => {
            let mut enc = lzf_rust::LzfWriter::new(&mut w, 65535).map_err(other)?;
            let mut buf = vec![0; 65535];
            loop {
                let n = input.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                lzf_rust::LzfWrite::write_all(&mut enc, &buf[..n]).map_err(other)?;
            }
            enc.finish().map_err(other)?;
        }
        "lzfse" => {
            lzfse_rust::LzfseRingEncoder::default().encode(&mut input, &mut w)?;
        }
        "bzip3" => {
            stream::compress(
                input,
                &mut w,
                BlockSize::mib(1).map_err(other)?,
                Jobs::SERIAL,
            )
            .map_err(other)?;
        }
        _ => return Err(Error::Unsupported),
    }
    w.flush()?;
    Ok(())
}

pub(super) fn write(
    out: &mut File,
    id: &str,
    kind: Kind,
    entries: &[Entry],
    paths: &[PathBuf],
    p: &Progress,
) -> Result<()> {
    if kind == Kind::Stream {
        return encode(id, pack::input(&paths[0], &entries[0], p)?, out);
    }
    let (r, w) = io::pipe()?;
    thread::scope(|scope| {
        let worker = scope.spawn(move || encode(id, BufReader::new(r), out));
        let result = pack::archive_data(BufWriter::new(w), kind, entries, paths, p);
        let encoded = worker.join().map_err(|_| Error::Changed)?;
        p.check()?;
        result?;
        encoded
    })
}
struct Output<'a> {
    w: BufWriter<io::PipeWriter>,
    remaining: u64,
    p: &'a Progress,
}
impl Write for Output<'_> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        if self.p.cancel.load(Relaxed) || b.len() as u64 > self.remaining {
            return Err(io::Error::other("Cancelled or too large"));
        }
        self.w.write_all(b)?;
        self.remaining -= b.len() as u64;
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.w.flush()
    }
}
fn decode(id: &str, file: File, w: io::PipeWriter, p: &Progress) -> Result<()> {
    let mut f = BufReader::new(file);
    let mut out = Output {
        w: BufWriter::new(w),
        remaining: MAX_BYTES + (512 << 20),
        p,
    };
    match id {
        "lzop" => {
            let header = lzop::read_header(&mut f).map_err(other)?;
            if header.flags & (lzop::flags::FILTER | lzop::flags::EXTRA_FIELD) != 0 {
                return Err(Error::Unsupported);
            }
            lzop::decompress(&mut f, &mut out, &header).map_err(other)?;
        }
        "lzf" => {
            let mut reader = lzf_rust::LzfReader::new(&mut f);
            let mut buf = vec![0; 65535];
            loop {
                let n = lzf_rust::LzfRead::read(&mut reader, &mut buf).map_err(other)?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n])?;
            }
        }
        "lzfse" => {
            lzfse_rust::LzfseRingDecoder::default()
                .decode(&mut f, &mut out)
                .map_err(other)?;
        }
        "bzip3" => {
            let mut header = [0; 9];
            f.read_exact(&mut header)?;
            if &header[..5] != b"BZ3v1" {
                return Err(Error::Changed);
            }
            // Bound the BWT workspace even if the stream advertises huge blocks.
            if u32::from_le_bytes(header[5..].try_into().unwrap()) > 32 << 20 {
                return Err(Error::Limit);
            }
            let input = header.as_slice().chain(&mut f);
            let mut decoder = bzip3_rs::read::Decoder::new(input).map_err(other)?;
            io::copy(&mut decoder, &mut out)?;
        }
        _ => return Err(Error::Unsupported),
    }
    if f.read(&mut [0])? != 0 {
        return Err(Error::Changed);
    }
    out.flush()?;
    Ok(())
}
pub(super) fn visit(
    file: File,
    id: &str,
    kind: Kind,
    path: &Path,
    p: &Progress,
    mode: &mut Mode<'_>,
) -> Result<()> {
    let packed = file.metadata()?.len();
    let (r, w) = io::pipe()?;
    thread::scope(|scope| {
        let worker = scope.spawn(move || decode(id, file, w, p));
        let result = extended::read_data(BufReader::new(r), kind, packed, path, p, mode);
        let decoded = worker.join().map_err(|_| Error::Changed)?;
        p.check()?;
        result?;
        decoded
    })
}
