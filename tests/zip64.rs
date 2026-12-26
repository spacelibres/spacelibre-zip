use spacelibre_zip::archive::{
    Error, Progress, create_split_zip, create_split_zip64, inspect, unpack,
};
use std::{fs, process::Command};
#[test]
fn forced_zip64() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let p = Progress::default();
    let src = base.join("sample.bin");
    let output = base.join("test.zip");
    let data = vec![81; 250000];
    fs::write(&src, &data).unwrap();
    let parts = create_split_zip64(&[src], &output, 0, "password", 65536, &p).unwrap();
    let mut last = fs::read(&output).unwrap();
    assert_eq!(&last[last.len() - 98..][..4], b"PK\x06\x06");
    let catalog = inspect(&parts[1], "", &p).unwrap();
    let restored = unpack(
        &parts[2],
        &catalog,
        "password",
        &Default::default(),
        Some(base),
        &p,
    )
    .unwrap()
    .unwrap();
    assert!(fs::read(restored.join("sample.bin")).unwrap() == data);
    let n = last.len();
    last[n - 34..n - 26].fill(255);
    fs::write(&output, last).unwrap();
    assert!(matches!(inspect(&output, "", &p), Err(Error::Changed)));
}
#[test]
#[ignore = "writes a real archive over 4 GiB and requires 7z"]
fn large_zip64() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let p = Progress::default();
    let big = base.join("big.bin");
    let tail = base.join("tail.txt");
    let dest = base.join("large.zip");
    let length = (1u64 << 32) + 12345;
    fs::File::create(&big).unwrap().set_len(length).unwrap();
    fs::write(&tail, b"beyond 4 GiB").unwrap();
    let parts = create_split_zip(&[big, tail], &dest, 0, "", 1 << 30, &p).unwrap();
    assert_eq!(parts.len(), 5);
    assert!(
        parts
            .iter()
            .all(|path| path.metadata().unwrap().len() <= 1 << 30)
    );
    let catalog = inspect(&parts[4], "", &p).unwrap();
    assert_eq!(catalog.size, length + 12);
    let out = unpack(&dest, &catalog, "", &Default::default(), Some(base), &p)
        .unwrap()
        .unwrap();
    assert_eq!(fs::metadata(out.join("big.bin")).unwrap().len(), length);
    assert_eq!(fs::read(out.join("tail.txt")).unwrap(), b"beyond 4 GiB");
    let check = Command::new("7z").arg("t").arg(&dest).output().unwrap();
    assert!(
        check.status.success(),
        "{} {}",
        String::from_utf8_lossy(&check.stdout),
        String::from_utf8_lossy(&check.stderr)
    );
}
