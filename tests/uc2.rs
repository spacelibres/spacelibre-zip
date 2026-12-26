use spacelibre_zip::archive::{Error, Progress, create, create_volumes, inspect, unpack};
use std::{fs, io::Cursor, path::Path, process::Command, sync::atomic::Ordering::Relaxed};
use unarc_rs::uc2::uc2_archive::Uc2Archive;

fn corpus() -> Vec<u8> {
    let mut v = b"SpaceLibre Ultra\n".repeat(6000);
    v.extend((0..=255u8).cycle().take(80000));
    let mut x = 29u32;
    for _ in 0..100000 {
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        v.push((x >> 24) as u8);
    }
    v
}

#[test]
fn independent_decode_and_selection() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let p = Progress::default();
    let dest = root.join("write.uc2");
    let files = ["FILE.BIN", "EMPTY", "A"].map(|s| root.join(s));
    let data = [corpus(), vec![], vec![b'A']];
    for (name, bytes) in files.iter().zip(&data) {
        fs::write(name, bytes).unwrap();
    }
    create(&files, &dest, 6, "", &p).unwrap();
    let bytes = fs::read(&dest).unwrap();
    assert!(bytes.len() < data[0].len() / 2);
    let mut ar = Uc2Archive::new(Cursor::new(&bytes)).unwrap();
    for _ in 0..3 {
        let e = ar.get_next_entry().unwrap().unwrap();
        let idx = files
            .iter()
            .position(|path| path.ends_with(&e.name))
            .unwrap();
        assert_eq!(e.compress_info.method, 3);
        assert_eq!(ar.read(&e).unwrap(), data[idx]);
    }
    assert!(ar.get_next_entry().unwrap().is_none());
    let path = root.join("no-suffix");
    fs::rename(dest, &path).unwrap();
    let cat = inspect(&path, "", &p).unwrap();
    assert_eq!(cat.entries.len(), 3);
    let out = unpack(&path, &cat, "", &["FILE.BIN".into()].into(), Some(root), &p)
        .unwrap()
        .unwrap();
    assert_eq!(fs::read(out.join("FILE.BIN")).unwrap(), data[0]);
    assert!(!out.join("EMPTY").exists());
    unpack(&path, &cat, "", &Default::default(), None, &p).unwrap();
}

#[test]
fn corrupt_header_index_payload_and_missing_part() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let path = root.join("x.uc2");
    let src = root.join("DATA.BIN");
    // A single literal exercises the file checksum without repeated LZ
    // copies cancelling out in the format's XOR accumulator.
    fs::write(&src, b"A").unwrap();
    let p = Progress::default();
    create(std::slice::from_ref(&src), &path, 6, "", &p).unwrap();
    let cat = inspect(&path, "", &p).unwrap();
    let original = fs::read(&path).unwrap();
    for i in [0, 4, 8, 12, 13, 17, 21, 26, original.len() - 1] {
        let mut bytes = original.clone();
        bytes[i] ^= 128;
        fs::write(&path, bytes).unwrap();
        assert!(inspect(&path, "", &p).is_err(), "{i}");
    }
    fs::write(&path, &original[..original.len() - 1]).unwrap();
    assert!(inspect(&path, "", &p).is_err());
    let mut bytes = original.clone();
    bytes[29] ^= 1;
    fs::write(&path, bytes).unwrap();
    assert!(unpack(&path, &cat, "", &Default::default(), Some(root), &p).is_err());
    assert_eq!(fs::read_dir(root).unwrap().count(), 2);
    fs::write(&src, corpus()).unwrap();
    let parts = create_volumes(&[src], &root.join("parts.uc2"), 6, "", 8192, &p).unwrap();
    assert!(parts.len() > 3);
    fs::remove_file(&parts[1]).unwrap();
    assert!(matches!(inspect(&parts[0], "", &p), Err(Error::Volume(2))));
}

#[test]
fn limits_and_names() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let path = root.join("x.uc2");
    let p = Progress::default();
    for name in ["lower.txt", "LONGER123.BIN", "中文", "U$~COMM.TXT"] {
        let source = root.join(name);
        fs::write(&source, b"test").unwrap();
        assert!(create(&[source], &path, 6, "", &p).is_err());
        assert!(!path.exists());
    }
    let source = root.join("LARGE");
    fs::File::create(&source)
        .unwrap()
        .set_len((64 << 20) + 1)
        .unwrap();
    assert!(matches!(
        create(std::slice::from_ref(&source), &path, 6, "", &p),
        Err(Error::Limit)
    ));
    p.cancel.store(true, Relaxed);
    assert!(create(&[source], &path, 6, "", &p).is_err());
    assert!(!path.exists());
}

fn oracle(root: &Path, args: &[&str]) {
    let tool =
        std::env::var_os("UC2_REFERENCE").expect("set UC2_REFERENCE to absolute uc2 executable");
    let out = Command::new(tool)
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
#[ignore = "klauspost/uc2 1.0.0"]
fn reference_exchange() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let src = root.join("CHECK.BIN");
    let bytes = corpus();
    fs::write(&src, &bytes).unwrap();
    let p = Progress::default();
    let archive = root.join("ours.uc2");
    create(&[src], &archive, 6, "", &p).unwrap();
    oracle(root, &["t", "ours.uc2"]);
    let out = tempfile::tempdir().unwrap();
    fs::copy(archive, out.path().join("ours.uc2")).unwrap();
    oracle(out.path(), &["e", "ours.uc2"]);
    assert_eq!(fs::read(out.path().join("CHECK.BIN")).unwrap(), bytes);
    for method in ["atf", "atn", "att", "atst"] {
        let name = format!("{method}.uc2");
        oracle(root, &[method, &name, "CHECK.BIN"]);
        let path = root.join(name);
        let cat = inspect(&path, "", &p).unwrap();
        let extracted = unpack(&path, &cat, "", &Default::default(), Some(root), &p)
            .unwrap()
            .unwrap();
        assert_eq!(fs::read(extracted.join("CHECK.BIN")).unwrap(), bytes);
    }
}
