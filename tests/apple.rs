use spacelibre_zip::archive::{Progress, create, inspect, unpack};
use std::{fs, path::Path, process::Command};

fn compare(path: &Path) {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    let p = Progress::default();
    let cat = inspect(path, "", &p).unwrap();
    let dest = unpack(path, &cat, "", &Default::default(), Some(r), &p)
        .unwrap()
        .unwrap();
    let refs = [r.join("a"), r.join("b")];
    let output = Command::new(std::env::var_os("APPLE_REFERENCE").unwrap())
        .arg(path)
        .args(&refs)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{path:?} {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let roles = String::from_utf8(output.stdout).unwrap();
    assert_eq!(roles.lines().count(), cat.entries.len());
    for ((role, other), entry) in roles.lines().zip(refs).zip(&cat.entries) {
        assert_eq!(entry.name.ends_with(".rsrc"), role == "1");
        assert!(
            fs::read(dest.join(&entry.name)).unwrap() == fs::read(other).unwrap(),
            "{path:?}"
        );
    }
}

#[test]
#[ignore = "requires APPLE_REFERENCE and APPLE_FIXTURES"]
fn independent_exchange() {
    let samples = std::path::PathBuf::from(std::env::var_os("APPLE_FIXTURES").unwrap());
    // The independent v2 decoder rejects this v1 fixture. Check its fixed fork ranges.
    let v1 = samples.join("gshk.hfs.as");
    let raw = fs::read(&v1).unwrap();
    let dest = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let cat = inspect(&v1, "", &p).unwrap();
    let out = unpack(&v1, &cat, "", &Default::default(), Some(dest.path()), &p)
        .unwrap()
        .unwrap();
    assert_eq!(cat.entries.len(), 2);
    for e in cat.entries {
        let expected = if e.name.ends_with(".rsrc") {
            &raw[314..914]
        } else {
            &raw[914..943]
        };
        assert_eq!(fs::read(out.join(e.name)).unwrap(), expected);
    }
    for file in [
        "MacIP.RES.as",
        "hello__.as",
        "._GSHK",
        "._gshk.docs",
        "._Release.Notes",
    ] {
        compare(&samples.join(file));
    }
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    for n in [1, 127, 128, 129, 65_537] {
        let data = r.join("Guide");
        let resource = r.join("Guide.rsrc");
        fs::write(&data, (0..n).map(|i| i as u8).collect::<Vec<_>>()).unwrap();
        fs::write(&resource, vec![0x90; n + 3]).unwrap();
        for ext in ["macbin", "hqx"] {
            let path = r.join(format!("fork-{n}.{ext}"));
            create(
                &[resource.clone(), data.clone()],
                &path,
                6,
                "",
                &Progress::default(),
            )
            .unwrap();
            compare(&path);
        }
    }
    for n in [0, 1, 65537] {
        let data = r.join("Doc");
        let resource = r.join("Doc.rsrc");
        fs::write(&data, vec![1; n]).unwrap();
        fs::write(&resource, vec![2; n]).unwrap();
        for (i, (ext, inputs)) in [
            ("applesingle", vec![data.clone()]),
            ("applesingle", vec![resource.clone(), data.clone()]),
            ("appledouble", vec![resource.clone()]),
        ]
        .into_iter()
        .enumerate()
        {
            let path = r.join(format!("case{n}-{i}.{ext}"));
            create(&inputs, &path, 6, "", &Progress::default()).unwrap();
            compare(&path);
        }
    }
}

#[test]
fn macbinary_and_binhex_require_an_explicit_nonempty_resource() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    let p = Progress::default();
    let data = r.join("Résumé");
    let resource = r.join("Résumé.rsrc");
    let other = r.join("README.rsrc");
    fs::write(&data, []).unwrap();
    fs::write(&other, b"unrelated").unwrap();
    for ext in ["macbin", "hqx"] {
        let path = r.join(format!("pair.{ext}"));
        fs::write(&resource, []).unwrap();
        for bad in [&resource, &other] {
            assert!(create(&[data.clone(), bad.clone()], &path, 6, "", &p).is_err());
            assert!(!path.exists());
        }
        let bytes = vec![0x90; 65537];
        fs::write(&resource, &bytes).unwrap();
        let one = r.join(format!("one.{ext}"));
        create(std::slice::from_ref(&data), &one, 6, "", &p).unwrap();
        assert_eq!(inspect(&one, "", &p).unwrap().entries.len(), 1);
        create(&[data.clone(), resource.clone()], &path, 6, "", &p).unwrap();
        let cat = inspect(&path, "", &p).unwrap();
        assert_eq!(cat.entries.len(), 2);
        assert_eq!(cat.entries[0].size, 0);
        let out = unpack(
            &path,
            &cat,
            "",
            &["Résumé.rsrc".to_owned()].into(),
            Some(r),
            &p,
        )
        .unwrap()
        .unwrap();
        assert!(!out.join("Résumé").exists());
        assert!(fs::read(out.join("Résumé.rsrc")).unwrap() == bytes);
        let mut raw = fs::read(&path).unwrap();
        raw.truncate(raw.len() / 2);
        fs::write(&path, raw).unwrap();
        assert!(inspect(&path, "", &p).is_err());
    }
}

#[test]
fn explicit_pair_and_empty_forks() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    let data = r.join("Demo");
    let resource = r.join("Demo.rsrc");
    fs::write(&data, []).unwrap();
    fs::write(&resource, b"fork").unwrap();
    let path = r.join("file.applesingle");
    let p = Progress::default();
    create(&[data.clone(), resource.clone()], &path, 0, "", &p).unwrap();
    let cat = inspect(&path, "", &p).unwrap();
    assert_eq!(cat.entries.len(), 2);
    let dest = unpack(
        &path,
        &cat,
        "",
        &["Demo.rsrc".to_string()].into(),
        Some(r),
        &p,
    )
    .unwrap()
    .unwrap();
    assert_eq!(fs::read(dest.join("Demo.rsrc")).unwrap(), b"fork");
    assert!(!dest.join("Demo").exists());
    let only = r.join("one.applesingle");
    create(std::slice::from_ref(&data), &only, 0, "", &p).unwrap();
    assert_eq!(inspect(&only, "", &p).unwrap().entries.len(), 1);
    let other = r.join("else.rsrc");
    fs::write(&other, b"bad").unwrap();
    let bad = r.join("bad.applesingle");
    assert!(create(&[data.clone(), other], &bad, 0, "", &p).is_err());
    assert!(!bad.exists());
    assert!(create(&[data], &r.join("bad.appledouble"), 0, "", &p).is_err());
    let side = r.join("ok.appledouble");
    create(&[resource], &side, 0, "", &p).unwrap();
    let renamed = r.join("._example.zip");
    fs::copy(side, &renamed).unwrap();
    assert_eq!(
        inspect(&renamed, "", &p).unwrap().entries[0].name,
        "Demo.rsrc"
    );
}

#[test]
fn bounds_duplicates_overlap_and_traversal() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    let input = r.join("demo");
    fs::write(&input, b"data").unwrap();
    let file = r.join("demo.applesingle");
    let p = Progress::default();
    create(&[input], &file, 0, "", &p).unwrap();
    let good = fs::read(&file).unwrap();
    let cat = inspect(&file, "", &p).unwrap();
    let mut little = good.clone();
    for pos in [0, 4, 26, 30, 34, 38, 42, 46] {
        little[pos..pos + 4].reverse();
    }
    little[24..26].reverse();
    fs::write(&file, little).unwrap();
    assert_eq!(inspect(&file, "", &p).unwrap().entries[0].name, "demo");
    for (i, patch) in [
        (25, &[255][..]),
        (41, &[3]),
        (45, &[50]),
        (45, &[1]),
        (46, &[255]),
        (50, b"../x"),
        (50, b"C:\\x"),
        (50, b"NUL."),
    ] {
        let mut bytes = good.clone();
        bytes[i..i + patch.len()].copy_from_slice(patch);
        fs::write(&file, bytes).unwrap();
        assert!(inspect(&file, "", &p).is_err(), "{i}");
        assert!(unpack(&file, &cat, "", &Default::default(), Some(r), &p).is_err());
        assert_eq!(fs::read_dir(r).unwrap().count(), 2);
    }
    fs::write(&file, &good[..good.len() - 1]).unwrap();
    assert!(inspect(&file, "", &p).is_err());
}
