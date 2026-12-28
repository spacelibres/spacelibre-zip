//! Rebuild the exact signed portable ZIP in memory. The block index is
//! untrusted until the final ZIP hash matches. It cannot name files or URLs.
use super::blocks::*;
use super::*;
use std::collections::HashMap;
use std::ops::Range;

fn number(raw: &[u8]) -> usize {
    u32::from_le_bytes(raw[..4].try_into().unwrap()) as usize
}
type Cache = HashMap<[u8; 32], Vec<u8>>;
fn cache(directory: &Path) -> io::Result<Cache> {
    let mut cache = Cache::new();
    let server = DESKTOP.replace("spacelibre-zip", "spacelibre-zip-mcp");
    let mut budget = LIMIT;
    for name in app_files(&server).chain(OPTIONAL.iter().copied()) {
        let path = directory.join(name);
        let Ok(meta) = path.symlink_metadata() else {
            continue;
        };
        if !meta.is_file() || meta.len() > budget {
            continue;
        }
        let mut data = Vec::new();
        fs::File::open(path)?
            .take(meta.len())
            .read_to_end(&mut data)?;
        budget -= data.len() as u64;
        encode(&data, |bytes| {
            cache
                .entry(Sha256::digest(bytes).into())
                .or_insert_with(|| bytes.to_vec());
        })?;
    }
    Ok(cache)
}
pub(super) fn rebuild(
    dir: &Path,
    version: &str,
    expected: &str,
    mut get: impl FnMut(Range<usize>) -> io::Result<(usize, Vec<u8>)>,
) -> io::Result<Package> {
    let (total, mut bytes) = get(0..HEADER)?;
    if bytes.len() != HEADER
        || total > LIMIT as usize
        || &bytes[..4] != b"PK\x03\x04"
        || &bytes[30..] != INDEX
        || bytes[8..10] != [0, 0]
    {
        return Err(invalid());
    }
    let len = number(&bytes[18..]);
    let base = HEADER + len;
    if !(4 + RECORD..=MAX_INDEX).contains(&len)
        || !(len - 4).is_multiple_of(RECORD)
        || base >= total
    {
        return Err(invalid());
    }
    let mut read = |range: Range<usize>| -> io::Result<Vec<u8>> {
        let (size, data) = get(range.clone())?;
        if size != total || data.len() != range.len() {
            return Err(invalid());
        }
        Ok(data)
    };
    let map = read(HEADER..base)?;
    if &map[..4] != MAGIC {
        return Err(invalid());
    }
    bytes.extend(&map);
    let cache = cache(dir)?;
    // Refuse an implicit full ZIP transfer even if the server supports
    // ranges but the installed files cannot provide a single reusable block.
    if !map[4..]
        .as_chunks::<RECORD>()
        .0
        .iter()
        .any(|item| cache.contains_key(&item[8..]))
    {
        return Err(invalid());
    }
    let mut prev = base;
    let mut gaps = 0;
    for record in map[4..].as_chunks::<RECORD>().0 {
        let start = base.checked_add(number(record)).ok_or_else(invalid)?;
        let n = number(&record[4..]);
        let end = start.checked_add(n).ok_or_else(invalid)?;
        if start < prev || n == 0 || end > total {
            return Err(invalid());
        }
        prev = end;
        let hash: &[u8; 32] = record[8..].try_into().unwrap();
        if let Some(old) = cache.get(hash) {
            if old.len() != n {
                return Err(invalid());
            }
            if bytes.len() < start {
                gaps += 1;
                if gaps > 4096 {
                    return Err(invalid());
                }
                bytes.extend(read(bytes.len()..start)?);
            }
            bytes.extend(old);
        }
    }
    drop(cache);
    if bytes.len() < total {
        bytes.extend(read(bytes.len()..total)?);
    }
    Package::verified(version, bytes, expected)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires ZIP_BASE_DIR and ZIP_NEW with a release-tool portable ZIP"]
    fn local_delta() {
        let dir = PathBuf::from(std::env::var_os("ZIP_BASE_DIR").unwrap());
        let bytes = fs::read(std::env::var_os("ZIP_NEW").unwrap()).unwrap();
        let mut requests = 0;
        let mut transferred = 0;
        let pkg = rebuild(&dir, VERSION, &checksum(&bytes), |r| {
            transferred += r.len();
            requests += 1;
            Ok((bytes.len(), bytes[r].to_vec()))
        })
        .unwrap();
        println!(
            "delta {transferred}/{} ZIP bytes, {requests} requests",
            bytes.len()
        );
        assert!(pkg.bytes == bytes);
        assert!(transferred < bytes.len());
        let tmp = tempfile::tempdir().unwrap();
        assert!(pkg.stage(tmp.path()).unwrap().exe.is_file());
    }
    #[test]
    fn reuse_shifted_bytes_and_reject_invalid_ranges() {
        let dir = tempfile::tempdir().unwrap();
        let old: Vec<_> = (0..120000u32).flat_map(u32::to_le_bytes).collect();
        fs::write(dir.path().join(DESKTOP), &old).unwrap();
        let mut next = b"new header!".to_vec();
        next.extend(&old);
        let mut map = MAGIC.to_vec();
        let mut data: Vec<u8> = vec![];
        encode(&next, |part| {
            map.extend((data.len() as u32).to_le_bytes());
            map.extend((part.len() as u32).to_le_bytes());
            map.extend(Sha256::digest(part));
            data.extend(part);
        })
        .unwrap();
        let mut wire = vec![0; HEADER];
        wire[..4].copy_from_slice(b"PK\x03\x04");
        wire[18..22].copy_from_slice(&(map.len() as u32).to_le_bytes());
        wire[30..].copy_from_slice(INDEX);
        wire.extend(map);
        wire.extend(data);
        wire.extend([3, 0]);
        let sha = checksum(&wire);
        let empty = tempfile::tempdir().unwrap();
        let mut calls = 0;
        assert!(
            rebuild(empty.path(), "1.0.1", &sha, |r| {
                calls += 1;
                Ok((wire.len(), wire[r].to_vec()))
            })
            .is_err()
        );
        assert_eq!(calls, 2);
        let mut downloaded = 0;
        let pkg = rebuild(dir.path(), "1.0.1", &sha, |r| {
            downloaded += r.len();
            Ok((wire.len(), wire[r].to_vec()))
        })
        .unwrap();
        assert_eq!(pkg.bytes, wire);
        assert!(
            downloaded < wire.len() / 2,
            "{downloaded} of {}",
            wire.len()
        );
        assert!(
            rebuild(dir.path(), "1.0.1", &sha, |_| Ok((
                wire.len(),
                wire.clone()
            )))
            .is_err()
        );
        let last = wire.len() - 1;
        wire[last] ^= 1;
        assert!(
            rebuild(dir.path(), "1.0.1", &sha, |r| Ok((
                wire.len(),
                wire[r].to_vec()
            )))
            .is_err()
        );
        wire[HEADER + 4..HEADER + 8].fill(255);
        assert!(
            rebuild(dir.path(), "1.0.1", &sha, |r| Ok((
                wire.len(),
                wire[r].to_vec()
            )))
            .is_err()
        );
    }
}
