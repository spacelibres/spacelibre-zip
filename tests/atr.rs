use spacelibre_zip::archive::{AtrLayout::*, Error, Progress, create, create_atr, inspect, unpack};
use std::{fs, io::Cursor, sync::atomic::Ordering::Relaxed};
use unarc_rs::atr::{AtrArchive, AtrFilesystem};

const VTOC: usize = 16 + 359 * 128;
const SECOND: usize = 16 + 1023 * 128;
const SLOT: usize = VTOC + 128;
const FIRST: usize = 16 + 3 * 128;

#[test]
fn independent_reader_full_disks_and_auto_transitions() {
    let t = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let file = t.path().join("FILE_ID.DIZ");
    let inputs = std::slice::from_ref(&file);
    for (layout, width, sectors, max, len) in [
        (Dos20s, 128, 720, 707 * 125, 92176),
        (Dos25, 128, 1040, 1010 * 125, 133136),
        (Dos20d, 256, 720, 707 * 253, 183952),
    ] {
        let bytes: Vec<_> = (0..max).map(|i| (i * 17) as u8).collect();
        fs::write(&file, &bytes).unwrap();
        let disk = t.path().join(format!("full{width}-{sectors}.atr"));
        create(inputs, &disk, 6, "", &p).unwrap();
        let img = fs::read(&disk).unwrap();
        assert_eq!(img.len(), len);
        assert!(img[16..FIRST].iter().all(|&b| b == 0));
        if layout == Dos25 {
            assert_eq!(img[SLOT], 3);
            assert_eq!(&img[SECOND + 122..SECOND + 124], &[0, 0]);
        }
        let mut independent = AtrArchive::new(Cursor::new(&img)).unwrap();
        assert_eq!(independent.filesystem(), AtrFilesystem::AtariDos2);
        assert_eq!(
            (independent.sector_size(), independent.sectors()),
            (width, sectors)
        );
        let h = independent.get_next_entry().unwrap().unwrap();
        assert_eq!(h.name, "FILE_ID.DIZ");
        assert!(independent.read(&h).unwrap() == bytes);
        assert!(independent.get_next_entry().unwrap().is_none());
        let cat = inspect(&disk, "", &p).unwrap();
        assert_eq!(cat.size, max as u64);
        let dir = unpack(&disk, &cat, "", &Default::default(), Some(t.path()), &p)
            .unwrap()
            .unwrap();
        assert!(fs::read(dir.join("FILE_ID.DIZ")).unwrap() == bytes);
        fs::write(&file, vec![0; max + 1]).unwrap();
        let next = t.path().join(format!("next{width}-{sectors}.atr"));
        assert!(matches!(
            create_atr(inputs, &next, layout, None, &p),
            Err(Error::Limit)
        ));
        assert!(!next.exists());
        let result = create(inputs, &next, 6, "", &p);
        if layout == Dos20d {
            assert!(matches!(result, Err(Error::Limit)));
            assert!(!next.exists());
        } else {
            result.unwrap();
            assert_eq!(
                fs::metadata(&next).unwrap().len(),
                if layout == Dos25 { 183952 } else { 133136 }
            );
        }
    }
}

#[test]
fn full_directory_empty_files_selection_and_split() {
    let t = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let files: Vec<_> = (0..65)
        .map(|i| {
            let path = t.path().join(format!("DATA{i}"));
            fs::write(&path, vec![i as u8; [0, 125, 126, 253, 254][i % 5]]).unwrap();
            path
        })
        .collect();
    let disk = t.path().join("disk.atr");
    assert!(matches!(
        create(&files, &disk, 6, "", &p),
        Err(Error::Limit)
    ));
    for layout in [Dos20s, Dos25, Dos20d] {
        let output = t.path().join(format!("{layout:?}.atr"));
        create_atr(&files[..64], &output, layout, None, &p).unwrap();
        let mut ar = AtrArchive::new(fs::File::open(&output).unwrap()).unwrap();
        for file in &files[..64] {
            let entry = ar.get_next_entry().unwrap().unwrap();
            assert_eq!(entry.name, file.file_name().unwrap().to_str().unwrap());
            assert_eq!(ar.read(&entry).unwrap(), fs::read(file).unwrap());
        }
        assert!(ar.get_next_entry().unwrap().is_none());
        let renamed = output.with_extension("unknown");
        fs::rename(output, &renamed).unwrap();
        assert_eq!(inspect(&renamed, "", &p).unwrap().entries.len(), 64);
    }
    let parts = create_atr(&files[..64], &disk, Dos20d, Some(8192), &p).unwrap();
    let cat = inspect(&parts[0], "", &p).unwrap();
    assert_eq!(cat.volumes, 23);
    let set = ["DATA0".to_string(), "DATA63".to_string()].into();
    let dir = unpack(&parts[0], &cat, "", &set, Some(t.path()), &p)
        .unwrap()
        .unwrap();
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
    assert_eq!(fs::metadata(dir.join("DATA0")).unwrap().len(), 0);
    assert_eq!(fs::read(dir.join("DATA63")).unwrap(), vec![63; 253]);
    fs::remove_file(&parts[3]).unwrap();
    assert!(inspect(&parts[0], "", &p).is_err());
}

#[test]
fn mydos_long_links_and_padded_boot_slots_remain_readable() {
    let t = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let file = t.path().join("DATA.BIN");
    let bytes = (0u8..=255).cycle().take(600).collect::<Vec<_>>();
    fs::write(&file, &bytes).unwrap();
    for layout in [Dos20s, Dos20d] {
        let output = t.path().join(format!("{layout:?}.atr"));
        create_atr(std::slice::from_ref(&file), &output, layout, None, &p).unwrap();
        let mut img = fs::read(&output).unwrap();
        if layout == Dos20s {
            // MyDOS 16-bit links have the same bytes in slot zero.
            img[SLOT] |= 4;
        } else {
            img.splice(FIRST..FIRST, [0; 384]);
            img[2..4].copy_from_slice(&11520u16.to_le_bytes());
        }
        fs::write(&output, img).unwrap();
        let cat = inspect(&output, "", &p).unwrap();
        let out = unpack(&output, &cat, "", &Default::default(), Some(t.path()), &p)
            .unwrap()
            .unwrap();
        assert_eq!(fs::read(out.join("DATA.BIN")).unwrap(), bytes);
    }
}

#[test]
fn rejects_bad_names_limits_options_and_cancellation() {
    let t = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let dest = t.path().join("disk.atr");
    for name in [
        "low.TXT",
        "ABC.TxT",
        "BAD-.PRG",
        "长",
        "HELLO.LONG",
        "A.B.C",
        "A23456789",
        ".TXT",
    ] {
        let input = t.path().join(name);
        fs::write(&input, []).unwrap();
        assert!(
            matches!(create(&[input], &dest, 6, "", &p), Err(Error::AtrName(_))),
            "{name}"
        );
    }
    let dir = t.path().join("DIR");
    fs::create_dir(&dir).unwrap();
    assert!(matches!(
        create(&[dir], &dest, 6, "", &p),
        Err(Error::FlatOnly)
    ));
    let file = t.path().join("FULL");
    fs::write(&file, vec![0; 707 * 125]).unwrap();
    let empty = t.path().join("ZERO");
    fs::write(&empty, []).unwrap();
    let files = [file, empty];
    assert!(matches!(
        create_atr(&files, &dest, Dos20s, None, &p),
        Err(Error::Limit)
    ));
    assert!(matches!(
        create_atr(&files, &dest, Auto, Some(4095), &p),
        Err(Error::Limit)
    ));
    assert!(create_atr(&files, &dest.with_extension("zip"), Auto, None, &p).is_err());
    assert!(create(&files, &dest, 6, "password", &p).is_err());
    p.cancel.store(true, Relaxed);
    assert!(matches!(
        create(&files, &dest, 6, "", &p),
        Err(Error::Cancelled)
    ));
    assert!(!dest.exists());
}

#[test]
fn corrupt_geometry_allocation_links_and_paths_never_extract() {
    let t = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let disk = t.path().join("disk.atr");
    let a = t.path().join("AAA.BIN");
    let b = t.path().join("BBB.BIN");
    fs::write(&a, [1; 126]).unwrap();
    fs::write(&b, [2; 125]).unwrap();
    create_atr(&[a, b], &disk, Dos25, None, &p).unwrap();
    let cat = inspect(&disk, "", &p).unwrap();
    let original = fs::read(&disk).unwrap();
    let out = t.path().join("out");
    fs::create_dir(&out).unwrap();
    for case in 0..22 {
        let mut img = original.clone();
        match case {
            0 => img.truncate(img.len() - 1),
            1 => img.push(0),
            2 => img[2] ^= 1,
            3 => img[4] = 0,
            4 => img[VTOC + 1] ^= 1,
            5 => img[VTOC + 3] ^= 1,
            6 => img[SECOND] ^= 1,
            7 => img[SECOND + 122] ^= 1,
            8 => img[SLOT + 1] = 1,
            9 => img[SLOT + 3..SLOT + 5].copy_from_slice(&u16::MAX.to_le_bytes()),
            10 => img[SLOT + 16 + 3] = 4,
            11 => img[FIRST + 126] = 4,
            12 => img[FIRST + 127] = 126,
            13 => img[FIRST + 125] = 4,
            14 => img[SLOT] = 3,
            15 => img[SLOT + 5..SLOT + 8].copy_from_slice(b"NUL"),
            16 => img[SLOT + 5..SLOT + 9].copy_from_slice(b"../X"),
            17 => img[SLOT + 5..SLOT + 9].copy_from_slice(b"..\\X"),
            18 => img[SLOT + 21..SLOT + 24].copy_from_slice(b"AAA"),
            19 => img[FIRST + 125..FIRST + 127].copy_from_slice(&360u16.to_be_bytes()),
            20 => {
                img[VTOC + 10] |= 8;
                img[VTOC + 3] += 1;
            }
            _ => img[6] = 1,
        }
        fs::write(&disk, img).unwrap();
        assert!(inspect(&disk, "", &p).is_err(), "case {case}");
        assert!(
            unpack(&disk, &cat, "", &Default::default(), Some(&out), &p).is_err(),
            "case {case}"
        );
        assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
    }
}
