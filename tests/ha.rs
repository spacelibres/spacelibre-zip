use spacelibre_zip::archive::{Error, Progress, create, create_volumes, inspect, unpack};
use std::{fs, io::Cursor, sync::atomic::Ordering::Relaxed};
use unarc_rs::ha::ha_archive::HaArchive;

// HA 0.999 (val-khokhlov/ha f112fbe), "ha a1q sample.ha sample.txt".
const ORIGINAL: &[u8] = &[
    0x48, 0x41, 1, 0, 0x21, 0x27, 0, 0, 0, 0, 0x1c, 0, 0, 0xde, 0x70, 0xcd, 0x3e, 0x0b, 0x44, 0x30,
    0x6b, 0, 0x73, 0x61, 0x6d, 0x70, 0x6c, 0x65, 0x2e, 0x74, 0x78, 0x74, 0, 2, 1, 32, 0x29, 0x32,
    0x7e, 0x1b, 0xc6, 0xc8, 0x5a, 0x79, 0x0c, 0x10, 0x4a, 0xdb, 0x5d, 0x75, 0x01, 0x4b, 0x38, 0xa5,
    0xb0, 0xbd, 0xe4, 0xbc, 0xb0, 0xf5, 0xa3, 0x81, 0x31, 0xcb, 0x4b, 0xfb, 0xda, 0xec, 0x2c, 0xe7,
    0x72, 0xf2, 0x90, 0x63, 0xc0,
];

fn corpus(symbols: u32) -> Vec<u8> {
    let mut seed = 15u32;
    (0..320000)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed % symbols) as u8
        })
        .collect()
}

#[test]
fn original_ha_fixture_and_independent_decoder() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let p = Progress::default();
    let disk = root.join("sample.ha");
    fs::write(&disk, ORIGINAL).unwrap();
    let cat = inspect(&disk, "", &p).unwrap();
    let out = unpack(&disk, &cat, "", &Default::default(), Some(root), &p)
        .unwrap()
        .unwrap();
    let file = out.join("sample.txt");
    let bytes = b"SpaceLibre ZIP sample 2026. ".repeat(256);
    assert_eq!(fs::read(&file).unwrap(), bytes);
    for level in [0, 1, 6, 9] {
        let dest = root.join(format!("case{level}.ha"));
        create(std::slice::from_ref(&file), &dest, level, "", &p).unwrap();
        let raw = fs::read(&dest).unwrap();
        assert_eq!(raw[4], if level == 0 { 0x20 } else { 0x21 });
        let mut oracle = HaArchive::new(Cursor::new(raw)).unwrap();
        let h = oracle.get_next_entry().unwrap().unwrap();
        assert_eq!(h.name, "sample.txt");
        assert_eq!(oracle.read(&h).unwrap(), bytes);
        assert!(oracle.get_next_entry().unwrap().is_none());
    }
}

#[test]
fn rescaling_wraparound_nested_paths_and_numeric_parts() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let dir = root.join("folder");
    fs::create_dir_all(dir.join("child/empty")).unwrap();
    let p = Progress::default();
    fs::write(dir.join("zero"), []).unwrap();
    for symbols in [2, 4, 16, 255] {
        let bytes = corpus(symbols);
        fs::write(dir.join("child/test"), &bytes).unwrap();
        let path = root.join(format!("case{symbols}.ha"));
        let parts = create_volumes(std::slice::from_ref(&dir), &path, 6, "", 8192, &p).unwrap();
        let cat = inspect(&parts[0], "", &p).unwrap();
        assert_eq!(cat.entries.len(), 5);
        assert_eq!(cat.size, 320000);
        if symbols == 255 {
            assert_eq!(
                cat.entries.iter().find(|e| e.size != 0).unwrap().packed,
                Some(320000)
            )
        }
        let selection = ["folder/child".to_string()].into();
        let out = unpack(&parts[0], &cat, "", &selection, Some(root), &p)
            .unwrap()
            .unwrap();
        assert!(out.join("folder/child/empty").is_dir());
        assert!(!out.join("folder/zero").exists());
        assert!(fs::read(out.join("folder/child/test")).unwrap() == bytes);
        fs::remove_file(&parts[1]).unwrap();
        assert!(inspect(&parts[0], "", &p).is_err());
    }
}

#[test]
fn damaged_payload_invalid_headers_paths_and_cleanup() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let p = Progress::default();
    let dest = root.join("test.ha");
    let out = root.join("out");
    fs::create_dir(&out).unwrap();
    for case in 0..16 {
        let mut raw = ORIGINAL.to_vec();
        match case {
            0 => raw[5] = 0xff,
            1 => raw[13] ^= 1,
            2 => raw[9..13].copy_from_slice(&u32::MAX.to_le_bytes()),
            3 => raw[9..13].copy_from_slice(&1u32.to_le_bytes()),
            4 => raw[4] = 0x2f,
            5 => raw[4] = 0x20,
            6 => raw[2] = 2,
            7 => raw[22..26].copy_from_slice(b"../X"),
            8 => raw[22..26].copy_from_slice(b"..\\X"),
            9 => raw[22..26].copy_from_slice(b"NUL."),
            10 => raw[36..].fill(0),
            11 => raw[36..].fill(255),
            12 => raw[33] = 255,
            13 => raw[2] = 0,
            14 => raw.truncate(raw.len() - 1),
            _ => {
                raw[2] = 2;
                raw.extend_from_slice(&ORIGINAL[4..]);
            }
        }
        fs::write(&dest, &raw).unwrap();
        if let Ok(cat) = inspect(&dest, "", &p) {
            assert!(
                unpack(&dest, &cat, "", &Default::default(), Some(&out), &p).is_err(),
                "{case}"
            );
        }
        assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
    }
    let input = root.join("资料");
    fs::write(&input, [1]).unwrap();
    let path = root.join("bad.ha");
    assert!(matches!(
        create(&[input], &path, 6, "", &p),
        Err(Error::HaName(_))
    ));
    let file = root.join("demo");
    fs::write(&file, b"data").unwrap();
    assert!(create(std::slice::from_ref(&file), &path, 6, "key", &p).is_err());
    p.cancel.store(true, Relaxed);
    assert!(matches!(
        create(&[file], &path, 6, "", &p),
        Err(Error::Cancelled)
    ));
    assert!(!path.exists());
}

#[test]
fn large_files_are_stored_and_crc_checked() {
    let t = tempfile::tempdir().unwrap();
    let file = t.path().join("large");
    let size = (16 << 20) + 1;
    fs::File::create(&file).unwrap().set_len(size).unwrap();
    let dest = t.path().join("test.ha");
    let p = Progress::default();
    create(&[file], &dest, 9, "", &p).unwrap();
    let cat = inspect(&dest, "", &p).unwrap();
    assert_eq!(cat.entries[0].packed, Some(size));
    unpack(&dest, &cat, "", &Default::default(), None, &p).unwrap();
    use std::io::{Seek, SeekFrom, Write};
    let mut writer = fs::OpenOptions::new().write(true).open(&dest).unwrap();
    writer.seek(SeekFrom::End(-1)).unwrap();
    writer.write_all(&[1]).unwrap();
    drop(writer);
    assert!(unpack(&dest, &cat, "", &Default::default(), None, &p).is_err());
}

#[test]
#[ignore = "requires HA_BIN pointing to a reference HA 0.999 executable"]
fn original_ha_exchange() {
    use std::process::Command;
    let exe = std::env::var_os("HA_BIN").unwrap();
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let p = Progress::default();
    let run = |args: &[&str]| {
        let result = Command::new(&exe)
            .current_dir(root)
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success(), "{args:?} {result:?}");
    };
    let file = root.join("sample.bin");
    for symbols in [2, 4, 16, 255] {
        let data = corpus(symbols);
        fs::write(&file, &data).unwrap();
        let original = format!("ref{symbols}.ha");
        run(&["a1q", &original, "sample.bin"]);
        let input = root.join(original);
        let cat = inspect(&input, "", &p).unwrap();
        let dir = unpack(&input, &cat, "", &Default::default(), Some(root), &p)
            .unwrap()
            .unwrap();
        assert!(fs::read(dir.join("sample.bin")).unwrap() == data);
        for level in [0, 1, 6, 9] {
            let name = format!("a{symbols}_{level}.ha");
            create(
                std::slice::from_ref(&file),
                &root.join(&name),
                level,
                "",
                &p,
            )
            .unwrap();
            run(&["tq", &name]);
        }
    }
}
