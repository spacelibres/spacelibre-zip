//! Signed adjacent-release patch. Only verified bytecode reaches the decoder.
//! The result must also match the ordinary signed ZIP digest before staging.
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};
use std::io;

pub const HEADER: usize = 4 + 64 + 4 + 32 + 64;
pub const MAGIC: &[u8; 4] = b"SLD1";
pub(super) const LIMIT: usize = 192 << 20;

pub(super) fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "SpaceLibre ZIP delta")
}
pub fn verify_header(header: &[u8], target: &str, key: &[u8; 32]) -> io::Result<usize> {
    if header.len() != HEADER || &header[..4] != MAGIC || &header[4..68] != target.as_bytes() {
        return Err(invalid());
    }
    let signature = Signature::from_slice(&header[104..]).map_err(|_| invalid())?;
    VerifyingKey::from_bytes(key)
        .map_err(|_| invalid())?
        .verify_strict(&header[..104], &signature)
        .map_err(|_| invalid())?;
    let n = u32::from_le_bytes(header[68..72].try_into().unwrap()) as usize;
    if n == 0 || n > LIMIT - HEADER {
        return Err(invalid());
    }
    Ok(HEADER + n)
}
pub fn verify(input: &[u8], target: &str, key: &[u8; 32]) -> io::Result<()> {
    if input.len() < HEADER
        || verify_header(&input[..HEADER], target, key)? != input.len()
        || Sha256::digest(&input[HEADER..])[..] != input[72..104]
    {
        return Err(invalid());
    }
    Ok(())
}
