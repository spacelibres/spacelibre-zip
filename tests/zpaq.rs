use spacelibre_zip::archive::{Progress, create, inspect, inspect_snapshot, unpack};
use std::{fs, process::Command};

#[test]
fn restore_each_complete_revision() {
    use spacelibre_zip::archive::create_zpaq_journal;
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let dir = root.join("docs");
    fs::create_dir(&dir).unwrap();
    let p = Progress::default();
    let states: &[&[(&str, &str)]] = &[
        &[("a", "aaa")],
        &[("a", "aaa"), ("b", "")],
        &[("a", "bbb"), ("b", "")],
        &[("b", ""), ("c", "bbb")],
        &[("c", "bbb")],
        &[("c", "bbb")],
        &[],
    ];
    let mut previous = None;
    for (i, files) in states.iter().enumerate() {
        for file in fs::read_dir(&dir).unwrap() {
            fs::remove_file(file.unwrap().path()).unwrap();
        }
        for (name, data) in *files {
            fs::write(dir.join(name), data).unwrap();
        }
        let output = root.join(format!("v{i}.zpaq"));
        create_zpaq_journal(std::slice::from_ref(&dir), &output, previous.as_deref(), &p).unwrap();
        previous = Some(output);
    }
    let archive = previous.unwrap();
    let original = fs::read(&archive).unwrap();
    let latest = inspect(&archive, "", &p).unwrap();
    assert_eq!(latest.snapshot, Some(states.len()));
    assert_eq!(latest.history.len(), states.len());
    assert!(latest.history.windows(2).all(|w| w[0] < w[1]));
    for (i, files) in states.iter().enumerate() {
        let cat = inspect_snapshot(&archive, "", Some(i + 1), &p).unwrap();
        assert_eq!(cat.snapshot, Some(i + 1));
        assert_eq!(cat.history, latest.history);
        assert_eq!(cat.entries.len(), files.len() + 1);
        assert_eq!(
            cat.size,
            files.iter().map(|(_, s)| s.len() as u64).sum::<u64>()
        );
        let out = unpack(&archive, &cat, "", &Default::default(), Some(root), &p)
            .unwrap()
            .unwrap();
        let docs = out.join("docs");
        assert_eq!(fs::read_dir(&docs).unwrap().count(), files.len());
        for (name, data) in *files {
            let e = cat
                .entries
                .iter()
                .find(|e| e.name == format!("docs/{name}"))
                .unwrap();
            assert_eq!(e.size, data.len() as u64);
            assert_eq!(fs::read(docs.join(name)).unwrap(), data.as_bytes());
        }
    }
    assert_eq!(fs::read(&archive).unwrap(), original);
    let partial = root.join("partial.zpaq");
    fs::write(&partial, &original[..original.len() - 1]).unwrap();
    assert!(inspect_snapshot(&partial, "", Some(1), &p).is_err());
    assert!(inspect_snapshot(&archive, "", Some(0), &p).is_err());
    assert!(inspect_snapshot(&archive, "", Some(states.len() + 1), &p).is_err());
}

#[test]
fn incremental_and_bad_journal() {
    use spacelibre_zip::archive::create_zpaq_journal;
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let folder = root.join("photos");
    fs::create_dir(&folder).unwrap();
    let bytes = b"a zip demo".repeat(111111);
    fs::write(folder.join("old.bin"), &bytes).unwrap();
    let p = Progress::default();
    let a = root.join("one.zpaq");
    let b = root.join("two.zpaq");
    create_zpaq_journal(std::slice::from_ref(&folder), &a, None, &p).unwrap();
    let first = fs::read(&a).unwrap();
    fs::rename(folder.join("old.bin"), folder.join("新.bin")).unwrap();
    create_zpaq_journal(&[folder], &b, Some(&a), &p).unwrap();
    assert_eq!(fs::read(&a).unwrap(), first);
    let mut second = fs::read(&b).unwrap();
    assert!(second.starts_with(&first) && second.len() - first.len() < 1024);
    let cat = inspect(&b, "", &p).unwrap();
    let out = unpack(&b, &cat, "", &Default::default(), Some(root), &p)
        .unwrap()
        .unwrap();
    assert!(!out.join("photos/old.bin").exists());
    assert!(fs::read(out.join("photos/新.bin")).unwrap() == bytes);
    for n in [
        0,
        1,
        103,
        first.len() - 1,
        first.len() + 1,
        second.len() - 26,
    ] {
        fs::write(&b, &second[..n]).unwrap();
        assert!(inspect(&b, "", &p).is_err());
    }
    second[66] ^= 1;
    fs::write(&b, second).unwrap();
    assert!(inspect(&b, "", &p).is_err());
}

#[test]
fn compressed_stream_rejects_bad_trailer() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path();
    let file = dir.join("sample.txt");
    let ar = dir.join("sample.zpaq");
    let p = Progress::default();
    fs::write(&file, b"abcdefgh".repeat(4096)).unwrap();
    create(&[file], &ar, 6, "", &p).unwrap();
    assert!(inspect_snapshot(&ar, "", Some(1), &p).is_err());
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
    let inputs = [root.join("folder")];
    let first = root.join("ours.zpaq");
    spacelibre_zip::archive::create_zpaq_journal(&inputs, &first, None, &p).unwrap();
    fs::write(root.join("folder/new.txt"), b"increment").unwrap();
    spacelibre_zip::archive::create_zpaq_journal(
        &inputs,
        &root.join("ours2.zpaq"),
        Some(&first),
        &p,
    )
    .unwrap();
    run(&["extract", "ours2.zpaq", "-to", "outside/"]);
    assert_eq!(
        fs::read(root.join("outside/folder/new.txt")).unwrap(),
        b"increment"
    );
    assert!(fs::read(root.join("outside/folder/demo.txt")).unwrap() == bytes);
    run(&["extract", "ours2.zpaq", "-until", "1", "-to", "history/"]);
    assert!(!root.join("history/folder/new.txt").exists());
    assert!(fs::read(root.join("history/folder/demo.txt")).unwrap() == bytes);
    for method in ["0", "1", "2"] {
        let name = format!("journal{method}.zpaq");
        let file = root.join(&name);
        run(&["add", &name, "folder", "-method", method]);
        let cat = inspect(&file, "", &p).unwrap_or_else(|e| panic!("method {method}: {e:?}"));
        let out = unpack(&file, &cat, "", &Default::default(), Some(root), &p)
            .unwrap()
            .unwrap();
        assert!(fs::read(out.join("folder/demo.txt")).unwrap() == bytes);
        assert!(out.join("folder/empty").is_file());
        fs::copy(root.join("folder/demo.txt"), root.join("folder/copy.txt")).unwrap();
        fs::remove_file(root.join("folder/empty")).unwrap();
        run(&["add", &name, "folder", "-method", method]);
        let prior = inspect_snapshot(&file, "", Some(1), &p).unwrap();
        assert_eq!(prior.history.len(), 2);
        let old = unpack(&file, &prior, "", &Default::default(), Some(root), &p)
            .unwrap()
            .unwrap();
        assert!(!old.join("folder/copy.txt").exists());
        assert_eq!(fs::read(old.join("folder/empty")).unwrap(), b"");
        assert!(fs::read(old.join("folder/demo.txt")).unwrap() == bytes);
        let cat = inspect(&file, "", &p).unwrap();
        let out = unpack(&file, &cat, "", &Default::default(), Some(root), &p)
            .unwrap()
            .unwrap();
        assert!(!out.join("folder/empty").exists());
        assert!(fs::read(out.join("folder/copy.txt")).unwrap() == bytes);
        fs::write(root.join("folder/empty"), []).unwrap();
        fs::remove_file(root.join("folder/copy.txt")).unwrap();
        let len = file.metadata().unwrap().len();
        fs::OpenOptions::new()
            .write(true)
            .open(&file)
            .unwrap()
            .set_len(len - 1)
            .unwrap();
        assert!(inspect(&file, "", &p).is_err());
    }
}
