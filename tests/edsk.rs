use format198x_amstrad_cpc_dsk as cpc;
use spacelibre_zip::archive::{Progress, create, inspect, unpack};
use std::{fs, path::Path};

fn amstrad_disk() -> Vec<u8> {
    let payload = b"code".repeat(5_000);
    cpc::amsdos::master(&[
        cpc::amsdos::File {
            name: "DEMO.BIN",
            contents: cpc::amsdos::Contents::Binary {
                data: &payload,
                load: 0x4000,
                entry: 0x4001,
            },
        },
        cpc::amsdos::File {
            name: "SECOND.TXT",
            contents: cpc::amsdos::Contents::Text(b"another file"),
        },
    ])
    .unwrap()
}

#[test]
fn cpm_extents_selection_and_rejected_names() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let ar = root.join("test.dsk");
    let mut bytes = amstrad_disk();
    let p = Progress::default();
    let directory = 512;
    let (a, b) = bytes[directory..directory + 64].split_at_mut(32);
    a.swap_with_slice(b);
    fs::write(&ar, &bytes).unwrap();
    let cat = inspect(&ar, "", &p).unwrap();
    assert_eq!(cat.entries.len(), 2);
    let chosen = ["DEMO.BIN".to_string()].into_iter().collect();
    let out = unpack(&ar, &cat, "", &chosen, Some(root), &p)
        .unwrap()
        .unwrap();
    assert!(!out.join("SECOND.TXT").exists());
    assert!(fs::read(out.join("DEMO.BIN")).unwrap()[128..] == b"code".repeat(5000));
    // Bad user, extent gap, invalid allocation, cross-linked files, path
    // separators, Windows device names, and an unsupported metadata record.
    for (pos, patch) in [
        (0, &[1u8][..]),
        (12, &[2]),
        (16, &[1]),
        (16, &[255]),
        (64 + 16, &[2]),
        (32 + 1, b"../X    "),
        (32 + 1, b"CON     "),
        (32 + 1, b"BAD\\NAME"),
        (13, &[255]),
        (14, &[1]),
        (15, &[129]),
        (12, &[0]),
    ] {
        let mut bad = bytes.clone();
        bad[directory + pos..directory + pos + patch.len()].copy_from_slice(patch);
        fs::write(&ar, bad).unwrap();
        assert!(inspect(&ar, "", &p).is_err(), "{pos} {patch:?}");
    }
    assert!(unpack(&ar, &cat, "", &chosen, Some(root), &p).is_err());
    assert!(!root.join("test (1)").exists());
    assert!(!root.join("X.BIN").exists());
}

#[test]
fn reject_invalid_tracks_lengths_and_flags() {
    let t = tempfile::tempdir().unwrap();
    let ar = t.path().join("bad.edsk");
    let p = Progress::default();
    let base = amstrad_disk();
    let extended = cpc::encode_extended(&cpc::parse(&base).unwrap()).unwrap();
    for disk in [&base, &extended] {
        for len in [0, 34, 255, 256, 511, disk.len() - 1] {
            fs::write(&ar, &disk[..len]).unwrap();
            assert!(inspect(&ar, "", &p).is_err());
        }
        for (pos, b) in [
            (0, 0),
            (48, 255),
            (49, 0),
            (256, 0),
            (272, 1),
            (273, 1),
            (276, 3),
            (277, 30),
            (280, 2),
            (281, 1),
            (282, 0xc6),
            (282, 0xc0),
            (283, 3),
            (284, 0x20),
            (285, 0x40),
        ] {
            let mut bad = disk.clone();
            bad[pos] = b;
            fs::write(&ar, bad).unwrap();
            assert!(inspect(&ar, "", &p).is_err(), "{pos} {b}");
        }
        let mut extra = disk.clone();
        extra.push(0);
        fs::write(&ar, extra).unwrap();
        assert!(inspect(&ar, "", &p).is_err());
    }
    for (pos, b) in [(52, 0), (52, 18), (52, 255), (287, 0), (287, 4)] {
        let mut bad = extended.clone();
        bad[pos] = b;
        fs::write(&ar, bad).unwrap();
        assert!(inspect(&ar, "", &p).is_err(), "{pos} {b}");
    }
    let code = cpc::plus3::code(b"test", 0x8000).unwrap();
    let mut disk = cpc::plus3::master(&[cpc::plus3::File {
        name: "DEMO.BIN",
        bytes: &code,
    }])
    .unwrap();
    let header = disk.windows(9).position(|b| b == b"PLUS3DOS\x1a").unwrap();
    disk[header + 127] ^= 1;
    fs::write(&ar, disk).unwrap();
    assert!(inspect(&ar, "", &p).is_err());
}

#[test]
fn split_and_cancel_both_layouts() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let input = root.join("files.txt");
    fs::write(&input, b"split image").unwrap();
    for suffix in ["dsk", "edsk"] {
        let p = Progress::default();
        let ar = root.join(format!("parts.{suffix}"));
        let paths = spacelibre_zip::archive::create_volumes(
            std::slice::from_ref(&input),
            &ar,
            6,
            "",
            65536,
            &p,
        )
        .unwrap();
        let out = extract(&paths[1]);
        assert_eq!(fs::read(out.join("files.txt")).unwrap(), b"split image");
        fs::remove_file(&paths[1]).unwrap();
        assert!(inspect(&paths[0], "", &p).is_err());
        p.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        let cancelled = root.join(format!("cancelled.{suffix}"));
        assert!(create(std::slice::from_ref(&input), &cancelled, 6, "", &p).is_err());
        assert!(!cancelled.exists());
    }
}

fn extract(path: &Path) -> std::path::PathBuf {
    let p = Progress::default();
    let cat = inspect(path, "", &p).unwrap();
    unpack(path, &cat, "", &Default::default(), path.parent(), &p)
        .unwrap()
        .unwrap()
}

#[test]
fn independent_cpc_and_spectrum_disks() {
    let t = tempfile::tempdir().unwrap();
    let data = (0..20_001).map(|i| (i % 251) as u8).collect::<Vec<_>>();
    let ams = cpc::amsdos::master(&[
        cpc::amsdos::File {
            name: "DEMO.BIN",
            contents: cpc::amsdos::Contents::Binary {
                data: &data,
                load: 0x4000,
                entry: 0x4001,
            },
        },
        cpc::amsdos::File {
            name: "README.TXT",
            contents: cpc::amsdos::Contents::Text(b"sample"),
        },
    ])
    .unwrap();
    let code = cpc::plus3::code(&data, 0x4000).unwrap();
    let plus = cpc::plus3::master(&[cpc::plus3::File {
        name: "DEMO.BIN",
        bytes: &code,
    }])
    .unwrap();
    for (standard, spectrum) in [(ams, false), (plus, true)] {
        let model = cpc::parse(&standard).unwrap();
        let extended = cpc::encode_extended(&model).unwrap();
        for (ext, bytes) in [("dsk", &standard), ("edsk", &extended)] {
            let ar = t.path().join(format!("fixture.{ext}"));
            fs::write(&ar, bytes).unwrap();
            let out = extract(&ar);
            let file = fs::read(out.join("DEMO.BIN")).unwrap();
            assert_eq!(file.len(), 128 + data.len());
            assert!(file[128..] == data);
            if spectrum {
                assert!(file == code);
            } else {
                assert_eq!(&file[1..12], b"DEMO    BIN");
                let text = fs::read(out.join("README.TXT")).unwrap();
                assert_eq!(text.len(), 128);
                assert!(text.starts_with(b"sample\x1a"));
            }
        }
    }
}

#[test]
fn exchange_fat12_both_layouts() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let p = Progress::default();
    let folder = root.join("books");
    fs::create_dir_all(folder.join("empty")).unwrap();
    let data = b"Rust\0".repeat(5000);
    fs::write(folder.join("notes.txt"), &data).unwrap();
    for ext in ["edsk", "dsk"] {
        let ar = root.join(format!("notes.{ext}"));
        create(std::slice::from_ref(&folder), &ar, 6, "", &p).unwrap();
        let encoded = fs::read(&ar).unwrap();
        assert_eq!(encoded.starts_with(b"EXTENDED CPC DSK File"), ext == "edsk");
        assert_eq!(encoded.len(), 256 + 160 * 4864);
        let mut model = cpc::parse(&encoded).unwrap();
        assert_eq!((model.tracks_per_side, model.sides), (80, 2));
        let raw = dsk_floppy::edsk::decode_edsk_bytes(&encoded).unwrap();
        let fat =
            fatfs::FileSystem::new(std::io::Cursor::new(raw), fatfs::FsOptions::new()).unwrap();
        let mut recovered = vec![];
        std::io::Read::read_to_end(
            &mut fat.root_dir().open_file("books/notes.txt").unwrap(),
            &mut recovered,
        )
        .unwrap();
        assert!(recovered == data);
        let out = extract(&ar);
        assert!(out.join("books/empty").is_dir());
        assert!(fs::read(out.join("books/notes.txt")).unwrap() == data);
        for tr in model.tracks.iter_mut().flatten() {
            tr.sectors.reverse();
        }
        let foreign = cpc::encode_extended(&model).unwrap();
        fs::write(&ar, foreign).unwrap();
        assert!(fs::read(extract(&ar).join("books/notes.txt")).unwrap() == data);
    }
}
