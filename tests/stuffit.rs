use spacelibre_zip::archive::{Progress, create, inspect, unpack};
use std::{fs, path::PathBuf};

#[test]
fn external_forks_and_methods() {
    let home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".cargo")))
        .unwrap();
    let fixtures = std::env::var_os("STUFFIT_FIXTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            fs::read_dir(home.join("registry/src"))
                .unwrap()
                .flatten()
                .map(|d| d.path().join("stuffit-0.4.2/tests/fixtures"))
                .find(|p| p.is_dir())
                .unwrap()
        });
    let root = tempfile::tempdir().unwrap();
    let p = Progress::default();
    for (sample, expected, bytes) in [
        (
            "wrapped_classic.sit.bin",
            "huff.txt",
            b"AAAAAAAA".as_slice(),
        ),
        (
            "windows_icon.sit.bin",
            "Folder/Icon",
            b"icon data".as_slice(),
        ),
    ] {
        let path = fixtures.join(sample);
        let cat = inspect(&path, "", &p).unwrap_or_else(|e| panic!("{sample} {e:?}"));
        let out = unpack(&path, &cat, "", &Default::default(), Some(root.path()), &p)
            .unwrap()
            .unwrap();
        assert_eq!(fs::read(out.join(expected)).unwrap(), bytes);
        if sample.starts_with("windows") {
            assert_eq!(
                fs::read(out.join("Folder/Icon.rsrc")).unwrap(),
                b"icon resource"
            );
        }
    }
    for (archive, name, n) in [
        ("test_m0.sit", "hello_m0.txt", 34),
        ("test_m13.sit", "hello_m13.txt", 86),
        ("test_m3_huffman.sit", "huff.txt", 8),
    ] {
        let path = fixtures.join(archive);
        let cat = inspect(&path, "", &p).unwrap_or_else(|e| panic!("{path:?} {e:?}"));
        let dir = unpack(&path, &cat, "", &Default::default(), Some(root.path()), &p)
            .unwrap_or_else(|e| panic!("{archive} {e:?}"))
            .unwrap();
        let restored = fs::read(dir.join(name)).unwrap();
        assert_eq!(restored.len(), n);
        let expected = stuffit::SitArchive::parse(&fs::read(path).unwrap()).unwrap();
        assert_eq!(
            expected.entries[0].decompressed_forks().unwrap().0,
            restored
        );
    }
}

#[test]
fn classic_runs_and_sit5_forks() {
    let t = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let root = t.path();
    let data = [
        vec![0x90; 1000],
        vec![b'Z'; 1000],
        vec![0; 1000],
        vec![1, 2, 0x90, 0x90],
    ]
    .concat();
    let input = root.join("runs.dat");
    fs::write(&input, &data).unwrap();
    let path = root.join("classic.sit");
    create(&[input], &path, 6, "", &p).unwrap();
    assert_eq!(fs::read(&path).unwrap()[23], 1);
    let check = |path: &std::path::Path| {
        let cat = inspect(path, "", &p).unwrap_or_else(|e| panic!("{path:?}: {e:?}"));
        let out = unpack(path, &cat, "", &Default::default(), Some(root), &p)
            .unwrap_or_else(|e| panic!("{path:?}: {e:?}"))
            .unwrap();
        assert!(fs::read(out.join("runs.dat")).unwrap() == data);
        out
    };
    check(&path);
    let archive = stuffit::SitArchive {
        entries: vec![stuffit::SitEntry {
            name: "runs.dat".into(),
            data_fork: data.clone(),
            resource_fork: b"resource".to_vec(),
            ..Default::default()
        }],
    };
    for method in [0, 13, 14, 15] {
        let file = root.join(format!("v5-{method}.sit"));
        fs::write(&file, archive.serialize_with_method(method).unwrap()).unwrap();
        let dir = check(&file);
        assert_eq!(fs::read(dir.join("runs.dat.rsrc")).unwrap(), b"resource");
    }
}

#[test]
fn huffman_and_crc() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let src = root.join("café");
    fs::create_dir(&src).unwrap();
    let bytes = b"abcd abc ab a".repeat(1024);
    fs::write(src.join("data"), &bytes).unwrap();
    let dest = root.join("a.sit");
    let p = Progress::default();
    create(&[src], &dest, 6, "", &p).unwrap();
    let mut encoded = fs::read(&dest).unwrap();
    assert!(encoded.len() < bytes.len());
    let foreign = stuffit::SitArchive::parse(&encoded).unwrap();
    assert_eq!(foreign.entries[1].data_method, 3);
    assert_eq!(foreign.entries[1].decompressed_forks().unwrap().0, bytes);
    let i = encoded.len() - 116;
    encoded[i] ^= 0x80;
    fs::write(&dest, &encoded).unwrap();
    let cat = inspect(&dest, "", &p).unwrap();
    assert!(unpack(&dest, &cat, "", &Default::default(), Some(root), &p).is_err());
    assert!(!root.join("a").exists());
    encoded[30] ^= 1;
    fs::write(&dest, &encoded).unwrap();
    assert!(inspect(&dest, "", &p).is_err());
}
