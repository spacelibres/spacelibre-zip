//! Wire format shared by the release packer and client. Each raw DEFLATE
//! segment ends with a full flush on a byte boundary, resetting the dictionary.
//! A final empty block closes the ZIP entry. No previous compressed ZIP is needed.
use flate2::{Compress, Compression, FlushCompress, Status};
use std::io;

pub const INDEX: &[u8; 10] = b"update.map";
pub const HEADER: usize = 30 + INDEX.len();
pub const RECORD: usize = 40;
pub const MAGIC: &[u8; 4] = b"SLZ1";
pub const MAX_INDEX: usize = 1 << 20;
const MIN: usize = 8192;
const MAX: usize = 65536;
const fn gear() -> [u64; 256] {
    let mut table = [0; 256];
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut i = 0;
    while i < 256 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        table[i] = seed;
        i += 1;
    }
    table
}
const GEAR: [u64; 256] = gear();

pub fn encode(mut input: &[u8], mut accept: impl FnMut(&[u8])) -> io::Result<()> {
    let mut buffer = vec![0; MAX * 2 + 1024];
    let mut deflate = Compress::new(Compression::new(6), false);
    while !input.is_empty() {
        let mut n = input.len().min(MIN);
        let mut gear = 0u64;
        while n < input.len().min(MAX) {
            gear = gear.wrapping_shl(1).wrapping_add(GEAR[input[n] as usize]);
            n += 1;
            if gear & 0x3fff == 0 {
                break;
            }
        }
        deflate.reset();
        let status = deflate.compress(&input[..n], &mut buffer, FlushCompress::Full)?;
        let len = deflate.total_out() as usize;
        if status != Status::Ok || deflate.total_in() != n as u64 || len == buffer.len() || len == 0
        {
            return Err(io::Error::other("incomplete DEFLATE block"));
        }
        accept(&buffer[..len]);
        input = &input[n..];
    }
    Ok(())
}
