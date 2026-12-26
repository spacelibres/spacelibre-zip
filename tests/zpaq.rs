use spacelibre_zip::archive::{Progress, create, inspect, unpack};
use std::{fs, process::Command};
#[test]
fn compressed_stream_rejects_bad_trailer() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path();
    let file = dir.join("sample.txt");
    let ar = dir.join("sample.zpaq");
    let p = Progress::default();
    fs::write(&file, b"abcdefgh".repeat(4096)).unwrap();
    create(&[file], &ar, 6, "", &p).unwrap();
    let mut bytes = fs::read(&ar).unwrap();
    assert!(bytes.len() < 8192);
    assert_eq!(bytes[16], 1);
    inspect(&ar, "", &p).unwrap();
    let n = bytes.len();
    bytes[n - 2] ^= 1;
    fs::write(&ar, &bytes).unwrap();
    assert!(inspect(&ar, "", &p).is_err());
    fs::write(&ar, &bytes[..n - 30]).unwrap();
    assert!(inspect(&ar, "", &p).is_err());
}
#[test]
#[ignore = "requires upstream zpaq 7.15 on PATH"]
fn stream_exchange() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let p = Progress::default();
    let folder = root.join("folder");
    fs::create_dir(&folder).unwrap();
    let mut bytes = b"repeated values with zeros \0\xff\n".repeat(40000);
    getrandom::fill(&mut bytes[0..5000]).unwrap();
    fs::write(folder.join("demo.txt"), &bytes).unwrap();
    fs::write(folder.join("empty"), []).unwrap();
    let run = |args: &[&str]| {
        let res = Command::new(std::env::var_os("ZPAQ_BIN").unwrap_or_else(|| "zpaq".into()))
            .args(args)
            .args(["-threads", "1"])
            .current_dir(root)
            .output()
            .unwrap();
        assert!(
            res.status.success(),
            "{args:?} {} {}",
            String::from_utf8_lossy(&res.stdout),
            String::from_utf8_lossy(&res.stderr)
        );
    };
    create(&[folder], &root.join("a.zpaq"), 6, "", &p).unwrap();
    run(&["extract", "a.zpaq", "-to", "out/"]);
    assert!(fs::read(root.join("out/folder/demo.txt")).unwrap() == bytes);
    assert!(root.join("out/folder/empty").is_file());
    for method in ["s0.0", "s0.0c64.1.255", "s0.0c1.1"] {
        let name = format!("input{method}.zpaq");
        run(&["add", &name, "folder/demo.txt", "-method", method]);
        let ar = root.join(name);
        let cat = inspect(&ar, "", &p).unwrap_or_else(|e| panic!("{method} {e:?}"));
        let dir = unpack(&ar, &cat, "", &Default::default(), Some(root), &p)
            .unwrap()
            .unwrap();
        assert!(fs::read(dir.join("folder/demo.txt")).unwrap() == bytes);
    }
    run(&["add", "journal.zpaq", "folder/demo.txt", "-method", "0"]);
    assert!(inspect(&root.join("journal.zpaq"), "", &p).is_err());
}
