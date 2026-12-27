use spacelibre_zip::archive::{Error, Progress, create, create_volumes, inspect, unpack};
use std::{fs, io::Cursor, sync::atomic::Ordering::Relaxed};
use unarc_rs::sqz::sqz_archive::SqzArchive;

fn noise(len: usize) -> Vec<u8> {
    let mut x = 53u32;
    (0..len)
        .map(|_| {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            (x >> 24) as u8
        })
        .collect()
}

#[test]
fn method_one_and_storage_exchange() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let p = Progress::default();
    let mut mixed = noise(40000);
    mixed.extend(b"SpaceLibre ZIP\n".repeat(80000));
    mixed.extend(noise(20000));
    let cases = [
        ("A.TXT", mixed, 1),
        ("BYTES", (0..=255u8).cycle().take(90000).collect(), 1),
        ("EMPTY", vec![], 0),
        ("NOISE.BIN", noise(40000), 0),
        ("LONG", vec![0; 3_000_000], 1),
        ("SMALL", b"hello".to_vec(), 0),
        ("LARGE", vec![7; (16 << 20) + 1], 0),
    ];
    let mut inputs = Vec::new();
    for (name, bytes, _) in &cases {
        let path = root.join(name);
        fs::write(&path, bytes).unwrap();
        inputs.push(path);
    }
    let path = root.join("write.sqz");
    create(&inputs, &path, 6, "", &p).unwrap();
    let mut ar = SqzArchive::new(fs::File::open(&path).unwrap()).unwrap();
    let mut seen = std::collections::HashSet::new();
    while let Some(h) = ar.get_next_entry().unwrap() {
        let (_, expected, method) = cases.iter().find(|(n, _, _)| **n == h.name).unwrap();
        assert!(seen.insert(h.name.clone()));
        assert_eq!(*method, h.method, "{}", h.name);
        if *method == 1 {
            assert!(h.compressed_size < h.original_size);
        }
        assert!(ar.read(&h).unwrap() == *expected);
    }
    assert_eq!(seen.len(), cases.len());
    let file = root.join("no-ext");
    fs::rename(path, &file).unwrap();
    let cat = inspect(&file, "", &p).unwrap();
    unpack(&file, &cat, "", &Default::default(), None, &p).unwrap();
    let dest = unpack(&file, &cat, "", &["A.TXT".into()].into(), Some(root), &p)
        .unwrap()
        .unwrap();
    assert!(fs::read(dest.join("A.TXT")).unwrap() == cases[0].1);
    assert!(!dest.join("BYTES").exists());
}

#[test]
fn header_checksum_path_and_payload() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let p = Progress::default();
    let src = root.join("DATA.TXT");
    let path = root.join("archive.sqz");
    fs::write(&src, b"compress me".repeat(1000)).unwrap();
    create(&[src], &path, 6, "", &p).unwrap();
    let original = fs::read(&path).unwrap();
    let cat = inspect(&path, "", &p).unwrap();
    let mut outside = original.clone();
    outside[28..36].copy_from_slice(b"..\\a.txt");
    outside[9] = outside[10..36].iter().copied().fold(0u8, u8::wrapping_add);
    fs::write(&path, &outside).unwrap();
    assert!(matches!(inspect(&path, "", &p), Err(Error::Unsafe(_))));
    assert!(unpack(&path, &cat, "", &Default::default(), Some(root), &p).is_err());
    assert!(!root.join("a.txt").exists());
    for i in [0, 5, 7, 9, 10, 12, 16, 24, 28, original.len() - 4] {
        let mut bad = original.clone();
        bad[i] ^= 2;
        fs::write(&path, bad).unwrap();
        assert!(inspect(&path, "", &p).is_err(), "{i}");
    }
    for i in [0, 8, 9, 15, 35, original.len() - 1] {
        fs::write(&path, &original[..i]).unwrap();
        assert!(inspect(&path, "", &p).is_err());
    }
    let mut corrupt = original.clone();
    corrupt[36] ^= 128;
    fs::write(&path, corrupt).unwrap();
    assert!(unpack(&path, &cat, "", &Default::default(), Some(root), &p).is_err());
    assert_eq!(fs::read_dir(root).unwrap().count(), 2);
    let mut extra = original.clone();
    extra.push(0);
    fs::write(&path, extra).unwrap();
    assert!(inspect(&path, "", &p).is_err());
    let mut password = original.clone();
    password.splice(8..8, [2, 4, 0, 0, 0, 0, 0]);
    fs::write(&path, password).unwrap();
    assert!(inspect(&path, "", &p).is_err());
    let mut comments = original[..8].to_vec();
    for _ in 0..10000 {
        comments.extend([1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    }
    comments.extend(&original[8..]);
    fs::write(&path, &comments).unwrap();
    assert_eq!(inspect(&path, "", &p).unwrap().size, cat.size);
    let mut ar = SqzArchive::new(Cursor::new(original)).unwrap();
    assert_eq!(ar.get_next_entry().unwrap().unwrap().method, 1);
}

#[test]
fn names_cancellation_and_parts() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let p = Progress::default();
    let dest = root.join("copy.sqz");
    for name in ["文字.txt", "123456789.txt", "long.ext2"] {
        let source = root.join(name);
        fs::write(&source, b"x").unwrap();
        assert!(matches!(
            create(&[source], &dest, 6, "", &p),
            Err(Error::SqzName(_))
        ));
        assert!(!dest.exists());
    }
    let src = root.join("DATA.BIN");
    fs::write(&src, noise(70000)).unwrap();
    let parts = create_volumes(std::slice::from_ref(&src), &dest, 6, "", 8192, &p).unwrap();
    let cat = inspect(&parts[0], "", &p).unwrap();
    unpack(&parts[0], &cat, "", &Default::default(), None, &p).unwrap();
    fs::remove_file(&parts[1]).unwrap();
    assert!(matches!(inspect(&parts[0], "", &p), Err(Error::Volume(2))));
    p.cancel.store(true, Relaxed);
    assert!(create(&[src], &dest, 6, "", &p).is_err());
    assert!(!dest.exists());
}
