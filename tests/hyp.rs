use spacelibre_zip::archive::{Error, Progress, create, create_volumes, inspect, unpack};
use std::{fs, sync::atomic::Ordering::Relaxed};

#[test]
fn mixed_members_selection_and_extensionless_input() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let p = Progress::default();
    let inputs = ["A.TXT", "B.BIN", "C", "EMPTY"].map(|s| root.join(s));
    let txt = b"SpaceLibre Hyper\n".repeat(30000);
    let mut seed = 13u32;
    let noise: Vec<u8> = (0..500000)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed % 31) as u8
        })
        .collect();
    fs::write(&inputs[0], &txt).unwrap();
    fs::write(&inputs[1], &noise).unwrap();
    fs::File::create(&inputs[2])
        .unwrap()
        .set_len((16 << 20) + 1)
        .unwrap();
    fs::write(&inputs[3], []).unwrap();
    let path = root.join("test.hyp");
    create(&inputs, &path, 6, "", &p).unwrap();
    let probe = root.join("probe");
    fs::rename(path, &probe).unwrap();
    let cat = inspect(&probe, "", &p).unwrap();
    assert_eq!(cat.entries.len(), 4);
    for e in &cat.entries {
        if e.name == "A.TXT" || e.name == "B.BIN" {
            assert!(e.packed.unwrap() < e.size);
        } else {
            assert_eq!(e.packed, Some(e.size));
        }
    }
    unpack(&probe, &cat, "", &Default::default(), None, &p).unwrap();
    let out = unpack(&probe, &cat, "", &["B.BIN".into()].into(), Some(root), &p)
        .unwrap()
        .unwrap();
    assert_eq!(fs::read(out.join("B.BIN")).unwrap(), noise);
    assert!(!out.join("A.TXT").exists());
    assert!(!out.join("C").exists());
}

#[test]
fn rejects_unsafe_names_damaged_and_truncated_streams() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let src = root.join("DATA.BIN");
    fs::write(&src, vec![14; 3000]).unwrap();
    let path = root.join("test.hyp");
    let p = Progress::default();
    create(&[src], &path, 6, "", &p).unwrap();
    let cat = inspect(&path, "", &p).unwrap();
    let raw = fs::read(&path).unwrap();
    assert_eq!(&raw[..4], b"\x1aHP\x25");
    let mut bad = raw.clone();
    bad[22..30].copy_from_slice(b"..\\x.bin");
    fs::write(&path, bad).unwrap();
    assert!(matches!(inspect(&path, "", &p), Err(Error::Unsafe(_))));
    assert!(unpack(&path, &cat, "", &Default::default(), Some(root), &p).is_err());
    assert!(!root.join("x.bin").exists());
    for at in [0, 2, 3, 4, 8, 16, 20, 21, 30, raw.len() - 1] {
        let mut bad = raw.clone();
        bad[at] ^= if at == 20 { 16 } else { 128 };
        fs::write(&path, bad).unwrap();
        assert!(
            unpack(&path, &cat, "", &Default::default(), Some(root), &p).is_err(),
            "{at}"
        );
    }
    for n in [0, 1, 21, 22, 29, raw.len() - 1] {
        fs::write(&path, &raw[..n]).unwrap();
        assert!(inspect(&path, "", &p).is_err());
    }
    assert_eq!(fs::read_dir(root).unwrap().count(), 2);
}

#[test]
fn names_parts_cancellation() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let p = Progress::default();
    let dest = root.join("out.hyp");
    for s in ["abcde.long", "中文", "longname9.bin"] {
        let path = root.join(s);
        fs::write(&path, b"sample").unwrap();
        assert!(matches!(
            create(&[path], &dest, 6, "", &p),
            Err(Error::HypName(_))
        ));
    }
    let input = root.join("DATA.BIN");
    let mut seed = 2u32;
    let data: Vec<u8> = (0..100000)
        .map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 24) as u8
        })
        .collect();
    fs::write(&input, data).unwrap();
    let parts = create_volumes(std::slice::from_ref(&input), &dest, 6, "", 8192, &p).unwrap();
    let cat = inspect(&parts[0], "", &p).unwrap();
    unpack(&parts[0], &cat, "", &Default::default(), None, &p).unwrap();
    fs::remove_file(&parts[1]).unwrap();
    assert!(matches!(inspect(&parts[0], "", &p), Err(Error::Volume(2))));
    p.cancel.store(true, Relaxed);
    assert!(create(&[input], &dest, 6, "", &p).is_err());
    assert!(!dest.exists());
}
