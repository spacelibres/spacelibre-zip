use spacelibre_zip::archive::{Error, Progress, create, create_volumes, inspect, unpack};
use std::{fs, io::Cursor, sync::atomic::Ordering::Relaxed};
use unarc_rs::arc::arc_archive::ArcArchive;

#[test]
fn methods_exchange_with_independent_reader() {
    let runs: Vec<_> = (0..=255u8)
        .flat_map(|b| std::iter::repeat_n(b, 12))
        .collect();
    let literal: Vec<_> = (0..=255u8).collect();
    for (level, expected, data) in [
        (0, 2, b"123456789".to_vec()),
        (9, 2, vec![]),
        (9, 2, literal.clone()),
        (
            1,
            3,
            [
                &[0x90; 4][..],
                &[42; 254],
                &[43; 255],
                &[44; 256],
                &[0; 65537],
            ]
            .concat(),
        ),
        (6, 4, b"ABAC".repeat(20000)),
        (6, 4, [b"ABA".repeat(5000), literal.clone()].concat()),
        (9, 8, runs.repeat(1500)),
        (9, 9, literal.repeat(1900)),
    ] {
        let t = tempfile::tempdir().unwrap();
        let p = Progress::default();
        let src = t.path().join("Demo-123.Bin");
        let dest = t.path().join("test.arc");
        fs::write(&src, &data).unwrap();
        create(&[src], &dest, level, "", &p).unwrap();
        assert_eq!(p.bytes.load(Relaxed), data.len() as u64);
        let archive = fs::read(&dest).unwrap();
        assert_eq!(
            archive[..2],
            [0x1a, expected],
            "level {level}, length {}",
            data.len()
        );
        assert_eq!(&archive[archive.len() - 2..], &[0x1a, 0]);
        assert_eq!(
            archive.len(),
            31 + u32::from_le_bytes(archive[15..19].try_into().unwrap()) as usize
        );
        if level == 0 {
            assert_eq!(&archive[23..25], &[0x3d, 0xbb]);
        }
        if expected != 2 {
            assert!(archive.len() < data.len() + 31);
        }
        let mut other = ArcArchive::new(Cursor::new(archive)).unwrap();
        let h = other.get_next_entry().unwrap().unwrap();
        assert_eq!(h.name, "Demo-123.Bin");
        assert_eq!(other.read(&h).unwrap(), data);
        assert!(other.get_next_entry().unwrap().is_none());
        let cat = inspect(&dest, "", &p).unwrap();
        let output = unpack(&dest, &cat, "", &Default::default(), Some(t.path()), &p)
            .unwrap()
            .unwrap();
        assert_eq!(fs::read(output.join("Demo-123.Bin")).unwrap(), data);
    }
}

#[test]
fn damaged_members_and_unsafe_names_do_not_publish() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let p = Progress::default();
    let src = root.join("valid");
    fs::write(&src, b"ABAC".repeat(2000)).unwrap();
    let archive = root.join("good.arc");
    create(std::slice::from_ref(&src), &archive, 6, "", &p).unwrap();
    let data = fs::read(&archive).unwrap();
    let out = root.join("out");
    fs::create_dir(&out).unwrap();
    let bad = root.join("bad.arc");
    for i in 0..6 {
        let mut bytes = data.clone();
        match i {
            0 => bytes[23] ^= 1,
            1 => bytes[2..10].copy_from_slice(b"../x.txt"),
            2 => bytes.truncate(bytes.len() - 3),
            3 => bytes[29..31].fill(255),
            4 => bytes[15..19].fill(255),
            _ => bytes.truncate(bytes.len() - 2),
        }
        fs::write(&bad, bytes).unwrap();
        let result = inspect(&bad, "", &p)
            .and_then(|cat| unpack(&bad, &cat, "", &Default::default(), Some(&out), &p));
        assert!(result.is_err(), "accepted case {i}");
        assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
        assert!(!root.join("x.txt").exists());
    }
    let rejected = root.join("new.arc");
    for name in [
        "123456789.a",
        "file.long",
        ".dot",
        "a.b.c",
        "two words",
        "图.bin",
    ] {
        let file = root.join(name);
        fs::write(&file, b"").unwrap();
        assert!(matches!(
            create(&[file], &rejected, 6, "", &p),
            Err(Error::ArcName(_))
        ));
    }
    assert!(matches!(
        create(&[out], &rejected, 6, "", &p),
        Err(Error::FlatOnly)
    ));
    assert!(create(&[src.clone(), src.clone()], &rejected, 6, "", &p).is_err());
    assert!(create(std::slice::from_ref(&src), &root.join("a.pak"), 6, "", &p).is_err());
    assert!(create(std::slice::from_ref(&src), &rejected, 6, "pw", &p).is_err());
    fs::File::create(&src)
        .unwrap()
        .set_len((256 << 20) + 1)
        .unwrap();
    assert!(matches!(
        create(std::slice::from_ref(&src), &rejected, 6, "", &p),
        Err(Error::Limit)
    ));
    p.cancel.store(true, Relaxed);
    assert!(matches!(
        create(&[src], &rejected, 6, "", &p),
        Err(Error::Cancelled)
    ));
    assert!(!rejected.exists());
}

#[test]
fn selective_read_and_missing_parts() {
    let t = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let a = t.path().join("a");
    let b = t.path().join("b.txt");
    fs::write(&a, [0; 8193]).unwrap();
    fs::write(&b, b"yes").unwrap();
    let parts = create_volumes(&[a, b], &t.path().join("all.arc"), 0, "", 4096, &p).unwrap();
    let cat = inspect(&parts[0], "", &p).unwrap();
    assert_eq!(cat.entries.len(), 2);
    let output = unpack(
        &parts[0],
        &cat,
        "",
        &["b.txt".to_string()].into(),
        Some(t.path()),
        &p,
    )
    .unwrap()
    .unwrap();
    assert!(!output.join("a").exists());
    assert_eq!(fs::read(output.join("b.txt")).unwrap(), b"yes");
    fs::remove_file(&parts[1]).unwrap();
    assert!(inspect(&parts[0], "", &p).is_err());
}
