use super::{Cursor, Digest, Read, Sha256, ZipArchive, checksum, patch, portable};
use ed25519_dalek::{Signer, SigningKey};
use flate2::{Compression, write::DeflateEncoder};
use std::io::{self, Write};

fn word(out: &mut Vec<u8>, n: usize) {
    out.extend(u32::try_from(n).unwrap().to_le_bytes())
}
fn blob(out: &mut Vec<u8>, bytes: &[u8]) {
    word(out, bytes.len());
    out.extend(bytes)
}

// Keep the current alignment across small changes (e.g. relocated instructions).
// Index every fourth source byte, but probe every target byte so unaligned
// insertions also resynchronize. Hash collisions cost space, never correctness.
fn difference(old: &[u8], new: &[u8], out: &mut Vec<u8>) {
    let bits = old.len().max(256).next_power_of_two().ilog2().clamp(8, 22);
    let slot = |a: &[u8]| {
        let v = u64::from_le_bytes(a[..8].try_into().unwrap());
        (v.wrapping_mul(0x9e3779b97f4a7c15) >> (64 - bits)) as usize
    };
    if old == new {
        if !old.is_empty() {
            word(out, 0);
            word(out, old.len() | 0x8000_0000);
        }
        return;
    }
    let mut table = vec![u32::MAX; 1 << bits];
    for i in (0..old.len().saturating_sub(7)).step_by(4) {
        table[slot(&old[i..])] = i as u32;
    }
    let flush = |out: &mut Vec<u8>, start: usize, bytes: &[u8]| {
        if bytes.is_empty() {
            return;
        }
        for (i, chunk) in bytes.chunks(4096).enumerate() {
            let pos = (start + i * 4096).min(old.len());
            let same = chunk
                .iter()
                .zip(&old[pos..])
                .filter(|(x, y)| x == y)
                .count();
            if same == chunk.len() {
                word(out, pos);
                word(out, chunk.len() | 0x8000_0000);
            } else if same < chunk.len() / 4 {
                word(out, old.len());
                blob(out, chunk);
            } else {
                word(out, pos);
                word(out, chunk.len());
                out.extend(
                    chunk
                        .iter()
                        .enumerate()
                        .map(|(i, b)| b.wrapping_sub(old.get(pos + i).copied().unwrap_or(0))),
                );
            }
        }
    };
    let (mut origin, mut base, mut i) = (0, 0, 0);
    while i + 16 <= new.len() {
        let aligned = origin + (i - base);
        if old.get(aligned..aligned + 8) == Some(&new[i..i + 8]) {
            i += 8;
            continue;
        }
        let hit = table[slot(&new[i..])] as usize;
        if hit < old.len() && old.get(hit..hit + 16) == Some(&new[i..i + 16]) {
            flush(out, origin, &new[base..i]);
            origin = hit;
            base = i;
            i += 16;
        } else {
            i += 1
        }
    }
    flush(out, origin, &new[base..]);
}

fn previous(zip: &mut ZipArchive<Cursor<&[u8]>>, name: &str) -> io::Result<Vec<u8>> {
    let mut raw = Vec::new();
    zip.by_name(name)?.read_to_end(&mut raw)?;
    Ok(raw)
}

pub fn build(old: &[u8], new: &[u8], key: &SigningKey) -> Vec<u8> {
    let mut before = ZipArchive::new(Cursor::new(old)).unwrap();
    let mut after = ZipArchive::new(Cursor::new(new)).unwrap();
    let mut zip = DeflateEncoder::new(Vec::new(), Compression::new(6));
    let mut payload = vec![];
    word(&mut payload, after.len() - 1);
    let mut last = 0;
    for i in 1..after.len() {
        let mut entry = after.by_index(i).unwrap();
        let start = entry.data_start().unwrap() as usize;
        blob(&mut payload, &new[last..start]);
        last = start + entry.compressed_size() as usize;
        let name = entry.name().unwrap();
        blob(&mut payload, name.as_bytes());
        let prior = previous(&mut before, &name).unwrap();
        let mut next = Vec::new();
        entry.read_to_end(&mut next).unwrap();
        payload.extend(Sha256::digest(&prior));
        word(&mut payload, next.len());
        difference(&prior, &next, &mut payload);
        zip.write_all(&payload).unwrap();
        payload.clear();
    }
    blob(&mut payload, &new[last..]);
    zip.write_all(&payload).unwrap();
    let body = zip.finish().unwrap();
    let mut file = patch::MAGIC.to_vec();
    file.extend(checksum(new).as_bytes());
    word(&mut file, body.len());
    file.extend(Sha256::digest(&body));
    file.extend(key.sign(&file).to_bytes());
    file.extend(body);
    patch::verify(&file, &checksum(new), key.verifying_key().as_bytes()).unwrap();
    let actual = patch::rebuild(
        &file[patch::HEADER..],
        |name| previous(&mut before, name),
        |bytes, out| {
            portable::blocks::encode(bytes, |packed| out.extend(packed))?;
            out.extend([3, 0]);
            Ok(())
        },
    )
    .unwrap();
    assert!(
        actual == new,
        "differential patch changed the signed archive"
    );
    file
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shifted_and_corrupt() {
        let old: Vec<u8> = (0..20000u32).flat_map(u32::to_le_bytes).collect();
        let mut new = b"offset".to_vec();
        new.extend(&old);
        new[5500] ^= 1;
        let mut ops = vec![];
        word(&mut ops, 1);
        blob(&mut ops, b"abc");
        blob(&mut ops, b"file");
        ops.extend(Sha256::digest(&old));
        word(&mut ops, new.len());
        difference(&old, &new, &mut ops);
        blob(&mut ops, b"tail");
        let mut z = DeflateEncoder::new(Vec::new(), Compression::fast());
        z.write_all(&ops).unwrap();
        let body = z.finish().unwrap();
        assert!(body.len() < old.len() / 10);
        let apply = |source: Vec<u8>| {
            patch::rebuild(
                &body,
                |_| Ok(source.clone()),
                |bytes, out| {
                    out.extend(bytes);
                    Ok(())
                },
            )
        };
        assert!(apply(old).unwrap() == [&b"abc"[..], &new, b"tail"].concat());
        assert!(apply(vec![1]).is_err());
        let k = SigningKey::from_bytes(&[33; 32]);
        let target = "3".repeat(64);
        let mut data = patch::MAGIC.to_vec();
        data.extend(target.as_bytes());
        word(&mut data, body.len());
        data.extend(Sha256::digest(&body));
        data.extend(k.sign(&data).to_bytes());
        data.extend(body);
        let verify = |d: &[u8]| patch::verify(d, &target, k.verifying_key().as_bytes());
        verify(&data).unwrap();
        data[7] ^= 1;
        assert!(verify(&data).is_err());
        data[7] ^= 1;
        data[patch::HEADER] ^= 1;
        assert!(verify(&data).is_err());
    }
    #[test]
    #[ignore = "two released or locally verified portable ZIPs"]
    fn pair() {
        let load = |name: &str| std::fs::read(std::env::var_os(name).unwrap()).unwrap();
        let old = load("OLD_ZIP");
        let new = load("NEW_ZIP");
        let delta = build(&old, &new, &SigningKey::from_bytes(&[49; 32]));
        println!("patch {} / {}", delta.len(), new.len());
    }
}
