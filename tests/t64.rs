use spacelibre_zip::archive::{Error, Progress, create, create_volumes, inspect, unpack};
use std::{fs, io::Cursor, sync::atomic::Ordering::Relaxed};
use unarc_rs::t64::T64Archive;

#[test]
fn independent_prg_reader_offsets_selection_and_magic() {
    let t = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let data = [
        ("HELLO.prg", vec![1, 8, 0]),
        (
            "DEMO-123 ABCDEFG.prg",
            [&[0, 0x20][..], &[0x55; 1500]].concat(),
        ),
        ("MAX.prg", [&[0, 0][..], &[0xaa; 65535]].concat()),
        ("END.prg", vec![0xfe, 0xff, 0]),
    ];
    let files: Vec<_> = data
        .iter()
        .map(|(name, bytes)| {
            let input = t.path().join(name);
            fs::write(&input, bytes).unwrap();
            input
        })
        .collect();
    let path = t.path().join("disk.t64");
    create(&files, &path, 6, "", &p).unwrap();
    assert_eq!(
        p.bytes.load(Relaxed),
        data.iter().map(|(_, v)| v.len() as u64).sum::<u64>()
    );
    let image = fs::read(&path).unwrap();
    assert_eq!(&image[..20], b"C64S tape image file");
    assert_eq!(&image[32..38], &[1, 1, 4, 0, 4, 0]);
    let mut reader = T64Archive::new(Cursor::new(&image)).unwrap();
    assert_eq!(reader.description(), "SPACELIBRE ZIP");
    let mut offset = 64 + data.len() * 32;
    for (name, raw) in &data {
        let h = reader.get_next_entry().unwrap().unwrap();
        assert_eq!(h.name, *name);
        assert_eq!(h.entry_type, 1);
        assert_eq!(h.type_byte, 0x82);
        assert_eq!(h.offset as usize, offset);
        assert_eq!(h.start_address.to_le_bytes(), raw[..2]);
        assert_eq!((h.end_address - h.start_address) as usize, raw.len() - 2);
        assert!(reader.read(&h).unwrap() == *raw);
        offset += raw.len() - 2;
    }
    assert!(reader.get_next_entry().unwrap().is_none());
    assert_eq!(offset, image.len());
    let renamed = path.with_extension("tape");
    fs::rename(path, &renamed).unwrap();
    let cat = inspect(&renamed, "", &p).unwrap();
    assert_eq!(cat.entries.len(), 4);
    let dir = unpack(
        &renamed,
        &cat,
        "",
        &["MAX.prg".to_string()].into(),
        Some(t.path()),
        &p,
    )
    .unwrap()
    .unwrap();
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    assert!(fs::read(dir.join("MAX.prg")).unwrap() == data[2].1);
}

#[test]
fn bad_directory_ranges_names_and_changed_tape_are_rejected() {
    let t = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let a = t.path().join("ONE.prg");
    let b = t.path().join("TWO.prg");
    fs::write(&a, [1, 8, 1, 2, 3]).unwrap();
    fs::write(&b, [2, 8, 4, 5, 6]).unwrap();
    let path = t.path().join("demo.t64");
    create(&[a, b], &path, 6, "", &p).unwrap();
    let image = fs::read(&path).unwrap();
    let cat = inspect(&path, "", &p).unwrap();
    let out = t.path().join("out");
    fs::create_dir(&out).unwrap();
    for i in 0..15 {
        let mut bytes = image.clone();
        match i {
            0 => bytes[0] = 0,
            1 => bytes[34] = 3,
            2 => bytes[36] = 3,
            3 => bytes[64] = 2,
            4 => bytes[65] = 0,
            5 => bytes[72..76].copy_from_slice(&96u32.to_le_bytes()),
            6 => bytes[104..108].copy_from_slice(&128u32.to_le_bytes()),
            7 => bytes[104..108].fill(0xff),
            8 => bytes[68..70].copy_from_slice(&0x0805u16.to_le_bytes()),
            9 => bytes[68..70].copy_from_slice(&0x0800u16.to_le_bytes()),
            10 => bytes[80..84].copy_from_slice(b"../X"),
            11 => bytes[80..83].copy_from_slice(b"NUL"),
            12 => bytes[112..115].copy_from_slice(b"ONE"),
            13 => bytes.truncate(bytes.len() - 1),
            _ => bytes.truncate(90),
        }
        fs::write(&path, bytes).unwrap();
        assert!(inspect(&path, "", &p).is_err(), "case {i}");
        assert!(unpack(&path, &cat, "", &Default::default(), Some(&out), &p).is_err());
        assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
        assert!(!t.path().join("X.prg").exists());
    }
}

#[test]
fn input_contract_and_split_tape() {
    let t = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let dst = t.path().join("demo.t64");
    for name in [
        "demo.prg",
        "PROGRAM.PRG",
        "X.bin",
        "TOO-LONG-NAME-123.prg",
        "图.prg",
        "UNDER_SCORE.prg",
    ] {
        let file = t.path().join(name);
        fs::write(&file, [1, 8, 42]).unwrap();
        assert!(matches!(
            create(&[file], &dst, 6, "", &p),
            Err(Error::PrgName(_))
        ));
    }
    let file = t.path().join("FILE.prg");
    let inputs = std::slice::from_ref(&file);
    for data in [
        vec![],
        vec![0],
        vec![1, 8],
        vec![255, 255, 1],
        vec![0; 65538],
    ] {
        fs::write(&file, &data).unwrap();
        assert!(matches!(
            create(inputs, &dst, 6, "", &p),
            Err(Error::PrgAddress(_))
        ));
    }
    let folder = t.path().join("DIR");
    fs::create_dir(&folder).unwrap();
    assert!(matches!(
        create(&[folder], &dst, 6, "", &p),
        Err(Error::FlatOnly)
    ));
    let programs: Vec<_> = (0..64)
        .map(|i| {
            let f = t.path().join(format!("P{i}.prg"));
            fs::write(&f, [1, 8, 42]).unwrap();
            f
        })
        .collect();
    assert!(matches!(
        create(&programs, &dst, 6, "", &p),
        Err(Error::Limit)
    ));
    assert!(!dst.exists());
    let full = t.path().join("full.t64");
    create(&programs[..63], &full, 6, "", &p).unwrap();
    assert_eq!(inspect(&full, "", &p).unwrap().entries.len(), 63);
    let bytes = [&[1, 8][..], &[63; 9000]].concat();
    fs::write(&file, &bytes).unwrap();
    assert!(create(inputs, &dst, 6, "secret", &p).is_err());
    let parts = create_volumes(inputs, &dst, 6, "", 4096, &p).unwrap();
    let cat = inspect(&parts[0], "", &p).unwrap();
    let dir = unpack(&parts[0], &cat, "", &Default::default(), Some(t.path()), &p)
        .unwrap()
        .unwrap();
    assert_eq!(fs::read(dir.join("FILE.prg")).unwrap(), bytes);
    fs::remove_file(&parts[1]).unwrap();
    assert!(inspect(&parts[0], "", &p).is_err());
    p.cancel.store(true, Relaxed);
    assert!(matches!(
        create(inputs, &dst, 6, "", &p),
        Err(Error::Cancelled)
    ));
}
