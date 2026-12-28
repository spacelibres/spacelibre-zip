//! Resume a single signed patch per installed desktop. Each cached piece is
//! atomically replaced, bound to the signed header and rechecked on reuse.
use super::*;
use std::ops::Range;
const STEP: usize = 512 * 1024;

fn part(dir: &Path, index: usize) -> PathBuf {
    dir.join(format!("part-{index}"))
}

pub(super) fn resume(
    dir: &Path,
    header: &[u8],
    total: usize,
    target: &str,
    key: &[u8; 32],
    mut get: impl FnMut(Range<usize>) -> io::Result<Vec<u8>>,
) -> io::Result<Vec<u8>> {
    if patch::verify_header(header, target, key)? != total {
        return Err(invalid());
    }
    fs::create_dir_all(dir)?;
    if !dir.symlink_metadata()?.is_dir() {
        return Err(invalid());
    }
    let id = Sha256::digest(header);
    let mut input = header.to_vec();
    for (index, start) in (patch::HEADER..total).step_by(STEP).enumerate() {
        let end = total.min(start + STEP);
        let cached = part(dir, index);
        let n = end - start;
        if cached
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() == (64 + n) as u64)
            && let Ok(bytes) = fs::read(&cached)
            && bytes.len() == 64 + n
            && bytes[..32] == id[..]
            && bytes[32..64] == Sha256::digest(&bytes[64..])[..]
        {
            input.extend(&bytes[64..]);
            continue;
        }
        let bytes = get(start..end)?;
        if bytes.len() != n {
            return Err(invalid());
        }
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(&id)?;
        temp.write_all(&Sha256::digest(&bytes))?;
        temp.write_all(&bytes)?;
        temp.persist(&cached).map_err(|e| e.error)?;
        input.extend(bytes);
    }
    if let Err(e) = patch::verify(&input, target, key) {
        discard(dir, total);
        return Err(e);
    }
    Ok(input)
}
pub(super) fn discard(dir: &Path, total: usize) {
    if dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        for i in 0..total.div_ceil(STEP) {
            let _ = fs::remove_file(part(dir, i));
        }
    }
}

pub(super) fn apply(dir: &Path, v: &str, sha: &str, bytes: &[u8]) -> io::Result<Package> {
    patch::verify(bytes, sha, channel::KEY)?;
    let server = DESKTOP.replace("spacelibre-zip", "spacelibre-zip-mcp");
    let zip = patch::rebuild(
        &bytes[patch::HEADER..],
        |name| {
            let allowed = app_files(&server)
                .chain(OPTIONAL.iter().copied())
                .find(|f| *f == name)
                .ok_or_else(invalid)?;
            let file = dir.join(allowed);
            let info = file.symlink_metadata()?;
            if !info.is_file() || info.len() > LIMIT {
                return Err(invalid());
            }
            fs::read(file)
        },
        |raw, out| {
            blocks::encode(raw, |chunk| out.extend(chunk))?;
            out.extend([3, 0]);
            Ok(())
        },
    )?;
    Package::verified(v, zip, sha)
}

#[test]
fn resume_checks_signature_offsets_and_cache() {
    use ed25519_dalek::{Signer, SigningKey};
    let k = SigningKey::from_bytes(&[9; 32]);
    let key = k.verifying_key();
    let sha = "8".repeat(64);
    let body = vec![43; STEP * 2 + 9];
    let mut header = patch::MAGIC.to_vec();
    header.extend(sha.as_bytes());
    header.extend((body.len() as u32).to_le_bytes());
    header.extend(Sha256::digest(&body));
    header.extend(k.sign(&header).to_bytes());
    let wire = [header.clone(), body].concat();
    let tmp = tempfile::tempdir().unwrap();
    let load = |h: &[u8], get: &mut dyn FnMut(Range<usize>) -> io::Result<Vec<u8>>| {
        resume(tmp.path(), h, wire.len(), &sha, key.as_bytes(), get)
    };
    assert!(
        load(&header, &mut |r| if r.start < patch::HEADER + STEP * 2 {
            Ok(wire[r].to_vec())
        } else {
            Err(io::ErrorKind::TimedOut.into())
        })
        .is_err()
    );
    fs::write(part(tmp.path(), 1), vec![0; STEP + 64]).unwrap();
    let mut received = 0;
    let out = load(&header, &mut |r| {
        received += r.len();
        Ok(wire[r].to_vec())
    })
    .unwrap();
    assert!(wire == out);
    assert_eq!(received, STEP + 9);
    header[99] ^= 1;
    assert!(load(&header, &mut |_| panic!("invalid header must not download")).is_err());
}
