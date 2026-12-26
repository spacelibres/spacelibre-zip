use super::*;
#[test]
fn portable_paths() {
    for name in [
        "..",
        "../hi",
        r"foo\..\bar",
        r"C:\foo",
        "/abc",
        "//abc",
        "a:b",
        "x./a",
        "nul.txt",
        "x/COM3",
        "./",
        "a/./..",
    ] {
        assert!(portable(name).is_err(), "{name}");
    }
    assert_eq!(portable(r".\中文\file").unwrap(), "中文/file");
}
#[test]
fn zip_round_trip_and_selection() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("资料");
    fs::create_dir_all(folder.join("empty")).unwrap();
    fs::write(folder.join("abc"), [1, 2, 3]).unwrap();
    let dest = root.path().join("资料.zip");
    let p = Progress::default();
    create(&[folder], &dest, 6, "秘密", &p).unwrap();
    let cat = inspect(&dest, "", &p).unwrap();
    assert_eq!(cat.size, 3);
    assert!(cat.entries.iter().any(|f| f.encrypted));
    assert!(unpack(&dest, &cat, "wrong", &HashSet::new(), Some(root.path()), &p).is_err());
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
    let out = unpack(
        &dest,
        &cat,
        "秘密",
        &HashSet::from(["资料/abc".into()]),
        Some(root.path()),
        &p,
    )
    .unwrap()
    .unwrap();
    assert!(out.ends_with("资料 (1)"));
    assert_eq!(fs::read(out.join("资料/abc")).unwrap(), [1, 2, 3]);
    assert!(!out.join("资料/empty").exists());
    let out = unpack(
        &dest,
        &cat,
        "秘密",
        &HashSet::from(["资料".into()]),
        Some(root.path()),
        &p,
    )
    .unwrap()
    .unwrap();
    assert!(out.join("资料/empty").is_dir());
    assert!(matches!(create(&[], &dest, 6, "", &p), Err(Error::Exists)));
}

#[test]
fn refuses_bad_zip_and_collisions() {
    for paths in [["good", "../evil"], ["a", "A"], ["C:/etc", "ok"]] {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("bad.zip");
        let mut zip = ZipWriter::new(File::create(&path).unwrap());
        for name in paths {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
        }
        zip.finish().unwrap();
        assert!(inspect(&path, "", &Progress::default()).is_err());
    }
}

#[test]
fn cancellation_and_corrupt_data_leave_no_output() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("a");
    fs::write(&source, "original").unwrap();
    let dest = root.path().join("a.zip");
    let p = Progress::default();
    p.cancel.store(true, Relaxed);
    assert!(matches!(
        create(std::slice::from_ref(&source), &dest, 0, "", &p),
        Err(Error::Cancelled)
    ));
    assert!(!dest.exists());
    p.cancel.store(false, Relaxed);
    create(&[source], &dest, 0, "", &p).unwrap();
    let mut bytes = fs::read(&dest).unwrap();
    let pos = bytes.windows(8).position(|s| s == b"original").unwrap();
    bytes[pos] ^= 1;
    fs::write(&dest, bytes).unwrap();
    let cat = inspect(&dest, "", &p).unwrap();
    assert!(unpack(&dest, &cat, "", &HashSet::new(), Some(root.path()), &p).is_err());
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
}

#[test]
fn reads_seven_tar_tgz() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("data.txt");
    fs::write(&source, "content").unwrap();
    for name in ["data.tar", "data.tar.gz", "data.7z"] {
        let path = root.path().join(name);
        if name.ends_with(".7z") {
            sevenz_rust2::compress_to_path(&source, &path).unwrap();
        } else {
            let mut tar = tar::Builder::new(Vec::new());
            tar.append_path_with_name(&source, "data.txt").unwrap();
            let bytes = tar.into_inner().unwrap();
            if name.ends_with("gz") {
                let mut gz =
                    flate2::write::GzEncoder::new(File::create(&path).unwrap(), Default::default());
                gz.write_all(&bytes).unwrap();
                gz.finish().unwrap();
            } else {
                fs::write(&path, bytes).unwrap()
            }
        }
        let p = Progress::default();
        let cat = inspect(&path, "", &p).unwrap();
        assert_eq!(cat.size, 7);
        unpack(&path, &cat, "", &HashSet::new(), None, &p).unwrap();
        let out = unpack(&path, &cat, "", &HashSet::new(), Some(root.path()), &p)
            .unwrap()
            .unwrap();
        assert_eq!(fs::read_to_string(out.join("data.txt")).unwrap(), "content");
    }
}

#[test]
fn rar_single_volume() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("test.rar");
    let mut builder = rars::Builder::new(rars::ArchiveVersion::Rar50);
    builder
        .add_bytes(
            "资料/hello.txt".as_bytes().to_vec(),
            b"hello".to_vec(),
            None,
            None,
        )
        .unwrap();
    fs::write(&path, builder.to_bytes().unwrap()).unwrap();
    let progress = Progress::default();
    let cat = inspect(&path, "", &progress).unwrap();
    let dest = unpack(
        &path,
        &cat,
        "",
        &HashSet::new(),
        Some(root.path()),
        &progress,
    )
    .unwrap()
    .unwrap();
    assert_eq!(fs::read(dest.join("资料/hello.txt")).unwrap(), b"hello");
}
