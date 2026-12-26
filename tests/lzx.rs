use spacelibre_zip::archive::{Error, Progress, create, create_volumes, inspect, unpack};
use std::{fs, sync::atomic::Ordering::Relaxed};
use unarc_rs::lzx::{LzxArchive, PackMode};

fn noise(n: usize) -> Vec<u8> {
    let mut seed = 3284599u32;
    (0..n)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as u8
        })
        .collect()
}

#[test]
fn independent_decoder_modes_chunk_boundaries_and_store_fallback() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let mixed = [noise(98000), b"Amiga LZX\n".repeat(130000), noise(45000)].concat();
    let files = [
        ("A.txt", mixed),
        ("B.bin", noise(524289)),
        ("C.txt", vec![1; 262144]),
        ("D", vec![12; 262145]),
        ("E", vec![]),
        ("F", vec![0x80; 63]),
        ("G", vec![0; 65]),
        ("H", vec![0; 261]),
    ];
    let inputs: Vec<_> = files
        .iter()
        .map(|(name, bytes)| {
            let path = root.join(name);
            fs::write(&path, bytes).unwrap();
            path
        })
        .collect();
    for level in [0, 1, 6, 9] {
        let disk = root.join(format!("case{level}.lzx"));
        let p = Progress::default();
        create(&inputs, &disk, level, "", &p).unwrap();
        let size = files.iter().map(|(_, data)| data.len() as u64).sum::<u64>();
        assert_eq!(p.bytes.load(Relaxed), size);
        let mut ar = LzxArchive::new(fs::File::open(&disk).unwrap()).unwrap();
        for (i, (name, expected)) in files.iter().enumerate() {
            let h = ar.get_next_entry().unwrap().unwrap();
            assert_eq!(h.name, *name);
            assert!(!h.merged);
            assert_eq!(h.crc32, crc32fast::hash(expected));
            if level == 0 || matches!(i, 1 | 4 | 5) {
                assert_eq!(h.pack_mode, PackMode::Stored);
            } else if i < 4 {
                assert_eq!(h.pack_mode, PackMode::Normal);
                assert!(h.packed_size < h.original_size);
            }
            assert!(h.packed_size <= h.original_size);
            assert!(ar.read(&h).unwrap() == *expected, "{level} {name}");
        }
        assert!(ar.get_next_entry().unwrap().is_none());
        let unknown = disk.with_extension("unknown");
        fs::rename(disk, &unknown).unwrap();
        let p = Progress::default();
        let cat = inspect(&unknown, "", &p).unwrap();
        assert_eq!(cat.size, size);
        unpack(&unknown, &cat, "", &Default::default(), None, &p).unwrap();
    }
}

#[test]
fn folders_latin1_selective_extract_and_slices() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let dir = root.join("docs");
    fs::create_dir_all(dir.join("empty")).unwrap();
    fs::write(dir.join("Øresund.txt"), b"Hello LZX".repeat(5000)).unwrap();
    fs::write(dir.join("data"), noise(30000)).unwrap();
    let path = root.join("archive.lzx");
    let p = Progress::default();
    let parts = create_volumes(&[dir], &path, 6, "", 4096, &p).unwrap();
    assert!(parts.len() > 2);
    let cat = inspect(&parts[0], "", &p).unwrap();
    assert_eq!(cat.entries.len(), 3);
    assert!(!cat.entries.iter().any(|e| e.name == "docs"));
    let selection = ["docs/empty".to_string(), "docs/Øresund.txt".to_string()].into();
    let out = unpack(&parts[0], &cat, "", &selection, Some(root), &p)
        .unwrap()
        .unwrap();
    assert!(out.join("docs/empty").is_dir());
    assert_eq!(
        fs::read(out.join("docs/Øresund.txt")).unwrap(),
        b"Hello LZX".repeat(5000)
    );
    assert!(!out.join("docs/data").exists());
    fs::remove_file(&parts[1]).unwrap();
    assert!(inspect(&parts[0], "", &p).is_err());
}

fn fix_crc(b: &mut [u8]) {
    b[26..30].fill(0);
    let end = 31 + usize::from(b[30]) + usize::from(b[14]);
    let crc = crc32fast::hash(&b[..end]);
    b[26..30].copy_from_slice(&crc.to_le_bytes());
}

#[test]
fn crc_limits_truncation_and_paths_fail_without_partial_files() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let out = root.join("out");
    fs::create_dir(&out).unwrap();
    let a = root.join("GOOD");
    let b = root.join("DATA");
    fs::write(&a, b"first").unwrap();
    fs::write(&b, b"byte".repeat(10000)).unwrap();
    let path = root.join("bad.lzx");
    let p = Progress::default();
    create(&[a, b], &path, 9, "", &p).unwrap();
    let original = fs::read(&path).unwrap();
    let second = 10 + 31 + 4 + 5;
    assert_eq!(original[second + 11], 2);
    for case in 0..14 {
        let mut img = original.clone();
        let h = &mut img[second..];
        match case {
            0 => h[26] ^= 1,
            1 => h[35] ^= 0x7f,
            2 => img.truncate(original.len() - 1),
            3 => img.truncate(second + 22),
            4 => img[10 + 31 + 4] ^= 1,
            5 => img.push(0),
            6 => img[0] = 0,
            _ => {
                match case {
                    7 => h[31..35].copy_from_slice(b"../X"),
                    8 => h[31..35].copy_from_slice(b"..\\X"),
                    9 => h[31..35].copy_from_slice(b"GOOD"),
                    10 => h[31..35].copy_from_slice(b"COM1"),
                    11 => h[2..6].copy_from_slice(&u32::MAX.to_le_bytes()),
                    12 => h[11] = 7,
                    _ => h[22] ^= 1,
                }
                fix_crc(h);
            }
        }
        fs::write(&path, img).unwrap();
        if let Ok(cat) = inspect(&path, "", &p) {
            assert!(
                unpack(&path, &cat, "", &Default::default(), Some(&out), &p).is_err(),
                "{case}"
            );
        }
        assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
        assert!(!root.join("X").exists());
    }
}

#[test]
fn directories_are_implicit_and_trailing_empty_files_are_visible() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path().join("parent");
    fs::create_dir_all(dir.join("child")).unwrap();
    fs::write(dir.join("child/data"), b"archive".repeat(5000)).unwrap();
    fs::write(dir.join("z-empty"), []).unwrap();
    let dest = t.path().join("folders.lzx");
    let p = Progress::default();
    create(&[dir], &dest, 6, "", &p).unwrap();
    let mut ar = LzxArchive::new(fs::File::open(&dest).unwrap()).unwrap();
    let empty = ar.get_next_entry().unwrap().unwrap();
    assert_eq!(empty.name, "parent/z-empty");
    assert!(ar.read(&empty).unwrap().is_empty());
    let payload = ar.get_next_entry().unwrap().unwrap();
    assert_eq!(payload.name, "parent/child/data");
    assert_eq!(ar.read(&payload).unwrap(), b"archive".repeat(5000));
    assert!(ar.get_next_entry().unwrap().is_none());
    let cat = inspect(&dest, "", &p).unwrap();
    let out = unpack(&dest, &cat, "", &Default::default(), Some(t.path()), &p)
        .unwrap()
        .unwrap();
    assert!(out.join("parent/z-empty").is_file());
    assert_eq!(
        fs::read(out.join("parent/child/data")).unwrap(),
        b"archive".repeat(5000)
    );
}

#[test]
fn name_and_size_limits_no_overwrite_and_cancel() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let p = Progress::default();
    let path = root.join("test.lzx");
    let non_latin = root.join("文件");
    fs::write(&non_latin, b"test").unwrap();
    assert!(matches!(
        create(&[non_latin], &path, 1, "", &p),
        Err(Error::LatinOnly(_))
    ));
    let dir = root.join("a".repeat(125));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("b".repeat(130)), []).unwrap();
    assert!(matches!(
        create(&[dir], &path, 6, "", &p),
        Err(Error::Limit)
    ));
    let input = root.join("file");
    fs::File::create(&input)
        .unwrap()
        .set_len((256 << 20) + 1)
        .unwrap();
    let inputs = std::slice::from_ref(&input);
    assert!(matches!(
        create(inputs, &path, 6, "", &p),
        Err(Error::Limit)
    ));
    fs::write(&input, b"test").unwrap();
    assert!(create(inputs, &path, 6, "secret", &p).is_err());
    assert!(!path.exists());
    fs::write(&path, b"existing").unwrap();
    assert!(matches!(
        create(inputs, &path, 1, "", &p),
        Err(Error::Exists)
    ));
    assert_eq!(fs::read(&path).unwrap(), b"existing");
    fs::remove_file(&path).unwrap();
    p.cancel.store(true, Relaxed);
    assert!(matches!(
        create(inputs, &path, 6, "", &p),
        Err(Error::Cancelled)
    ));
    assert!(!path.exists());
}
