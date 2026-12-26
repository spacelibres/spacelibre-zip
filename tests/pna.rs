use spacelibre_zip::archive::{Progress, create, inspect, unpack};
use std::{fs, path::Path, process::Command};

#[test]
fn validate_volume_chain() {
    use spacelibre_zip::archive::{create_split_pna, same_set};
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let src = root.join("file.bin");
    let mut data = vec![0; 74001];
    getrandom::fill(&mut data).unwrap();
    fs::write(&src, &data).unwrap();
    let p = Progress::default();
    for solid in [false, true] {
        let output = root.join(format!("native.{solid}.pna"));
        let make = || create_split_pna(std::slice::from_ref(&src), &output, 4096, solid, &p);
        let paths = make().unwrap();
        assert!(paths.len() > 10 && same_set(&paths));
        assert!(
            paths
                .iter()
                .all(|path| path.metadata().unwrap().len() <= 4096)
        );
        assert!(make().is_err());
        let cat = inspect(&paths[7], "", &p).unwrap();
        assert_eq!(cat.volumes, paths.len());
        let out = unpack(
            paths.last().unwrap(),
            &cat,
            "",
            &Default::default(),
            Some(root),
            &p,
        )
        .unwrap()
        .unwrap();
        assert!(fs::read(out.join("file.bin")).unwrap() == data);
        let mut original = fs::read(&paths[2]).unwrap();
        fs::copy(&paths[1], &paths[2]).unwrap();
        assert!(inspect(&paths[0], "", &p).is_err());
        original[64] ^= 1;
        fs::write(&paths[2], original).unwrap();
        assert!(inspect(&paths[0], "", &p).is_err());
        fs::remove_file(&paths[2]).unwrap();
        assert!(inspect(&paths[0], "", &p).is_err());
    }
}

#[test]
fn solid_reuses_history_and_rejects_corruption() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let src = root.join("docs");
    fs::create_dir(&src).unwrap();
    let mut bytes = vec![0; 8192];
    getrandom::fill(&mut bytes).unwrap();
    for i in 0..16 {
        fs::write(src.join(format!("{i}.bin")), &bytes).unwrap();
    }
    let p = Progress::default();
    let regular = root.join("regular.pna");
    let solid = root.join("solid.pna");
    create(std::slice::from_ref(&src), &regular, 6, "", &p).unwrap();
    spacelibre_zip::archive::create_solid_pna(&[src], &solid, None, &p).unwrap();
    let mut packed = fs::read(&solid).unwrap();
    let normal = fs::metadata(regular).unwrap().len();
    println!(
        "16 identical 8192-byte files: regular={normal} solid={}",
        packed.len()
    );
    assert!((packed.len() as u64) < normal / 2);
    let cat = inspect(&solid, "", &p).unwrap();
    let selection = std::collections::HashSet::from(["docs/9.bin".to_owned()]);
    let dir = unpack(&solid, &cat, "", &selection, Some(root), &p)
        .unwrap()
        .unwrap();
    assert!(fs::read(dir.join("docs/9.bin")).unwrap() == bytes);
    assert!(!dir.join("docs/1.bin").exists());
    let offset = packed.windows(4).position(|w| w == b"SDAT").unwrap() + 4;
    packed[offset] ^= 1;
    fs::write(&solid, packed).unwrap();
    assert!(inspect(&solid, "", &p).is_err());
    assert!(unpack(&solid, &cat, "", &selection, Some(root), &p).is_err());
    assert!(!root.join("solid (1)").exists());
}

#[test]
#[ignore = "needs the upstream pna CLI on PATH"]
fn pna_exchange() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let dir = root.join("资料");
    fs::create_dir_all(dir.join("empty")).unwrap();
    let mut data = vec![0; 180_000];
    getrandom::fill(&mut data).unwrap();
    data.extend(vec![15; 150_000]);
    fs::write(dir.join("a.bin"), &data).unwrap();
    fs::write(dir.join("empty.bin"), []).unwrap();
    fs::write(dir.join("末尾.txt"), b"hello").unwrap();
    let check = |out: &Path| {
        let d = out.join("资料");
        assert!(d.join("empty").is_dir());
        assert!(fs::read(d.join("a.bin")).unwrap() == data);
        assert_eq!(fs::read(d.join("empty.bin")).unwrap(), b"");
        assert_eq!(fs::read(d.join("末尾.txt")).unwrap(), b"hello");
    };
    let run = |args: &[&str]| {
        let out = Command::new("pna")
            .current_dir(root)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?} {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    let p = Progress::default();
    create(
        std::slice::from_ref(&dir),
        &root.join("ours.pna"),
        6,
        "",
        &p,
    )
    .unwrap();
    for solid in [false, true] {
        let name = format!("native{solid}");
        let output = root.join(format!("{name}.pna"));
        let paths = spacelibre_zip::archive::create_split_pna(
            std::slice::from_ref(&dir),
            &output,
            16384,
            solid,
            &p,
        )
        .unwrap();
        assert!(paths.len() > 2);
        run(&[
            "extract",
            "--file",
            &format!("{name}.part1.pna"),
            "--out-dir",
            &name,
        ]);
        check(&root.join(&name));
        let foreign = format!("other{solid}");
        let file = format!("{foreign}.pna");
        let mut args = vec![
            "create",
            "--file",
            &file,
            "--split",
            "16384",
            "--deflate",
            "-r",
            "资料",
        ];
        if solid {
            args.insert(1, "--solid");
        }
        run(&args);
        let path = root.join(format!("{foreign}.part2.pna"));
        let cat = inspect(&path, "", &p).unwrap();
        assert!(cat.volumes > 2);
        check(
            &unpack(&path, &cat, "", &Default::default(), Some(root), &p)
                .unwrap()
                .unwrap(),
        );
    }
    spacelibre_zip::archive::create_solid_pna(&[dir], &root.join("ours-solid.pna"), None, &p)
        .unwrap();
    run(&[
        "extract",
        "--file",
        "ours-solid.pna",
        "--out-dir",
        "solid-out",
    ]);
    check(&root.join("solid-out"));
    run(&["extract", "--file", "ours.pna", "--out-dir", "restored"]);
    check(&root.join("restored"));
    for method in ["--store", "--deflate", "--xz", "--zstd"] {
        let name = format!("test{method}.pna");
        run(&[
            "create",
            method,
            "--file",
            &name,
            "--preserve-timestamps",
            "-r",
            "资料",
        ]);
        let input = root.join(&name);
        let catalog = inspect(&input, "", &p).unwrap_or_else(|e| panic!("{name} {e:?}"));
        assert_eq!(catalog.size, data.len() as u64 + 5);
        let out = unpack(&input, &catalog, "", &Default::default(), Some(root), &p)
            .unwrap_or_else(|e| panic!("{name} {e:?}"))
            .unwrap();
        check(&out);
    }
    for method in ["--store", "--deflate", "--xz", "--zstd"] {
        let name = format!("solid{method}.pna");
        run(&["create", "--solid", method, "--file", &name, "-r", "资料"]);
        let input = root.join(&name);
        let cat = inspect(&input, "", &p).unwrap_or_else(|e| panic!("{name} {e:?}"));
        check(
            &unpack(&input, &cat, "", &Default::default(), Some(root), &p)
                .unwrap()
                .unwrap(),
        );
    }
}
