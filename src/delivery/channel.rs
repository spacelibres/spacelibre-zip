//! Shared by the desktop and the independent release mirror.
use ed25519_dalek::{Signature, VerifyingKey};
use std::{collections::BTreeMap, io};
pub const KEY: &[u8; 32] = include_bytes!("../../release.pub");
pub struct Channel {
    pub version: String,
    pub files: BTreeMap<String, String>,
}
fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid signed release index")
}
pub fn number(s: &str) -> io::Result<[u32; 3]> {
    let mut result = [0; 3];
    let mut parts = s.split('.');
    for n in &mut result {
        let p = parts.next().ok_or_else(invalid)?;
        *n = p.parse().map_err(|_| invalid())?;
        if n.to_string() != p {
            return Err(invalid());
        }
    }
    if parts.next().is_some() {
        return Err(invalid());
    }
    Ok(result)
}
pub fn verified(raw: &[u8], signature: &[u8]) -> io::Result<Channel> {
    parse(raw, signature, KEY)
}
fn parse(raw: &[u8], signature: &[u8], key: &[u8; 32]) -> io::Result<Channel> {
    let sig = Signature::from_slice(signature).map_err(|_| invalid())?;
    VerifyingKey::from_bytes(key)
        .map_err(|_| invalid())?
        .verify_strict(raw, &sig)
        .map_err(|_| invalid())?;
    let mut files = BTreeMap::new();
    for line in std::str::from_utf8(raw).map_err(|_| invalid())?.lines() {
        let (digest, name) = line.split_once("  ").ok_or_else(invalid)?;
        if digest.len() != 64
            || !digest.bytes().all(|b| b.is_ascii_hexdigit())
            || files.insert(name.to_owned(), digest.to_owned()).is_some()
        {
            return Err(invalid());
        }
    }
    let v = files
        .keys()
        .find_map(|x| {
            x.strip_prefix("spacelibre-zip-Windows-X64-")?
                .strip_suffix(".zip")
        })
        .ok_or_else(invalid)?
        .to_string();
    number(&v)?;
    if files.len() != 6 {
        return Err(invalid());
    }
    for (platform, ext) in [
        ("Windows-X64", "exe"),
        ("Linux-X64", "run"),
        ("macOS-Universal", "app.zip"),
    ] {
        if !files.contains_key(&format!("spacelibre-zip-{platform}-{v}.zip"))
            || !files.contains_key(&format!("spacelibre-zip-Setup-{platform}-{v}.{ext}"))
        {
            return Err(invalid());
        }
    }
    Ok(Channel { version: v, files })
}
#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    #[test]
    fn signed_index_rejects_mixed_versions_or_changes() {
        let k = SigningKey::from_bytes(&[7; 32]);
        let mut text = String::new();
        for (platform, ext) in [
            ("Windows-X64", "exe"),
            ("Linux-X64", "run"),
            ("macOS-Universal", "app.zip"),
        ] {
            for name in [
                format!("{platform}-1.2.3.zip"),
                format!("Setup-{platform}-1.2.3.{ext}"),
            ] {
                text.push_str(&format!("{}  spacelibre-zip-{name}\n", "7".repeat(64)));
            }
        }
        let run = |s: &str, signature: &[u8]| {
            parse(s.as_bytes(), signature, k.verifying_key().as_bytes())
        };
        let sig = k.sign(text.as_bytes()).to_bytes();
        assert_eq!(run(&text, &sig).unwrap().version, "1.2.3");
        let mixed = text.replacen("1.2.3", "1.2.4", 1);
        assert!(run(&mixed, &sig).is_err());
        assert!(run(&mixed, &k.sign(mixed.as_bytes()).to_bytes()).is_err());
        assert!(verified(text.as_bytes(), &sig).is_err());
    }
}
