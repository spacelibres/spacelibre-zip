use spacelibre_zip::archive::{Error, Progress, create, create_volumes, inspect, unpack};
use std::{fs, sync::atomic::Ordering::Relaxed};
use unarc_rs::lynx::LynxArchive;

use std::process::Command;
fn run(cmd: &mut Command) {
    let out = cmd.output().unwrap_or_else(|e| panic!("{cmd:?}: {e}"));
    assert!(
        out.status.success(),
        "{cmd:?}\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
#[ignore = "requires cbmconvert"]
fn lynx_exchange() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let archive = root.join("demo.lnx");
    let dest = root.join("out");
    fs::create_dir(&dest).unwrap();
    let p = Progress::default();
    let mut paths = vec![];
    let mut originals = vec![];
    for (i, len) in [1, 253, 254, 255, 508, 509, 8192, 12, 17, 511, 789]
        .into_iter()
        .enumerate()
    {
        let ext = ["prg", "seq", "usr"][i % 3];
        let name = format!("ITEM{i}.{ext}");
        let raw: Vec<_> = (0..len).map(|j| (j + i) as u8).collect();
        let path = root.join(&name);
        fs::write(&path, &raw).unwrap();
        paths.push(path);
        originals.push((name, raw));
    }
    create(&paths, &archive, 6, "", &p).unwrap();
    run(Command::new("cbmconvert")
        .current_dir(&dest)
        .args(["-N", "-l"])
        .arg(&archive));
    for (name, raw) in &originals {
        assert_eq!(
            fs::read(dest.join(name.to_ascii_lowercase())).unwrap(),
            *raw
        );
    }
    run(Command::new("cbmconvert")
        .current_dir(&dest)
        .args(["-L", "foreign.lnx", "-n"])
        .args(originals.iter().map(|(n, _)| n.to_ascii_lowercase())));
    let foreign = dest.join("foreign.lnx");
    let cat = inspect(&foreign, "", &p).unwrap();
    assert_eq!(cat.entries.len(), originals.len());
    let dir = unpack(&foreign, &cat, "", &Default::default(), Some(root), &p)
        .unwrap()
        .unwrap();
    for (name, raw) in originals {
        assert_eq!(fs::read(dir.join(name)).unwrap(), raw);
    }
}

#[test]
fn directory_and_block_boundaries() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let p = Progress::default();
    let mut paths = vec![];
    let mut originals = std::collections::HashMap::new();
    for i in 0..128 {
        let len = [0, 1, 2, 253, 254, 255, 507, 508, 509, 4096][i % 10];
        let ext = ["seq", "prg", "usr"][i % 3];
        let name = format!("PROGRAM {i:08}.{ext}");
        let data: Vec<_> = (0..len).map(|j| (i + j) as u8).collect();
        let path = root.join(&name);
        fs::write(&path, &data).unwrap();
        originals.insert(name, data);
        paths.push(path);
    }
    let path = root.join("test.lnx");
    create(&paths, &path, 6, "", &p).unwrap();
    let mut reader = LynxArchive::new(fs::File::open(&path).unwrap()).unwrap();
    assert_eq!(reader.entry_count(), 128);
    while let Some(e) = reader.get_next_entry().unwrap() {
        assert_eq!(reader.read(&e).unwrap(), originals[&e.name]);
    }
    let parts = create_volumes(&paths, &root.join("parts.lnx"), 6, "", 4096, &p).unwrap();
    let cat = inspect(&parts[0], "", &p).unwrap();
    assert_eq!(cat.entries.len(), originals.len());
    let selected = "PROGRAM 00000099.seq";
    let out = unpack(
        &parts[0],
        &cat,
        "",
        &[selected.to_string()].into(),
        Some(root),
        &p,
    )
    .unwrap()
    .unwrap();
    assert_eq!(fs::read_dir(&out).unwrap().count(), 1);
    assert_eq!(fs::read(out.join(selected)).unwrap(), originals[selected]);
    fs::remove_file(&parts[1]).unwrap();
    assert!(matches!(inspect(&parts[0], "", &p), Err(Error::Volume(2))));
}

#[test]
fn reject_ambiguous_names_oversize_and_cancel() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let p = Progress::default();
    let path = root.join("test.lnx");
    for name in [
        "mixed.prg",
        "UPPER.PRG",
        "DATA.rel",
        "BAD+.seq",
        "LONGER THAN 16 CHARS.usr",
    ] {
        let src = root.join(name);
        fs::write(&src, b"bad").unwrap();
        assert!(matches!(
            create(&[src], &path, 6, "", &p),
            Err(Error::LynxName(_))
        ));
        assert!(!path.exists());
    }
    let a = root.join("TEST.prg");
    let b = root.join("TEST.seq");
    fs::write(&a, b"a").unwrap();
    fs::write(&b, b"b").unwrap();
    assert!(matches!(
        create(&[a.clone(), b.clone()], &path, 6, "", &p),
        Err(Error::Duplicate(_))
    ));
    fs::File::create(&a)
        .unwrap()
        .set_len(65535 * 254 + 1)
        .unwrap();
    assert!(matches!(create(&[a], &path, 6, "", &p), Err(Error::Limit)));
    p.cancel.store(true, Relaxed);
    assert!(create(&[b], &path, 6, "", &p).is_err());
    assert!(!path.exists());
}

#[test]
fn strict_lengths_relative_files_and_unsafe_names() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let p = Progress::default();
    let path = root.join("test.lnx");
    let build = |record: &str| {
        let mut header = format!("1 *LYNX\r1\r{record}").into_bytes();
        header.resize(254, 0);
        header.extend(b"abc");
        header
    };
    fs::write(&path, build("TEST\r1\rP\r4\r")).unwrap();
    let cat = inspect(&path, "", &p).unwrap();
    assert_eq!(cat.size, 3);
    fs::write(&path, build("TEST\r1\rP\r")).unwrap();
    assert_eq!(inspect(&path, "", &p).unwrap().size, 3);
    for record in [
        "TEST\r1\rP\r5\r",
        "TEST\r2\rS\r2\r",
        "TEST\r1\rU\r1\r",
        "TEST\r1\rP\r4x\r",
        "TEST\r1\rP\r256\r",
        "TEST\r1\rR\r8\r4\r",
        "TEST\r2\rR\r0\r4\r",
        "TEST\r1\rX\r4\r",
        "TEST\r999999999\rS\r4\r",
        "TEST\r0\rD\r0\r",
        "../ESCAPE\r1\rP\r4\r",
        "..\\ESCAPE\r1\rP\r4\r",
        "C:FILE\r1\rP\r4\r",
        "BAD\0NAME\r1\rS\r4\r",
        "CON\r1\rP\r4\r",
    ] {
        fs::write(&path, build(record)).unwrap();
        assert!(inspect(&path, "", &p).is_err(), "{record:?}");
        assert!(unpack(&path, &cat, "", &Default::default(), Some(root), &p).is_err());
        assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    }
}
