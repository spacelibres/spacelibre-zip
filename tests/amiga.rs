use spacelibre_zip::archive::{Error, Progress, create, create_volumes, inspect, unpack};
use std::{fs, path::Path, process::Command, sync::atomic::Ordering::Relaxed};

fn source(root: &Path, n: usize) -> Vec<u8> {
    let data: Vec<_> = (0..n).map(|i| ((i * 19) ^ (i >> 8)) as u8).collect();
    fs::create_dir_all(root.join("demo/docs")).unwrap();
    fs::create_dir_all(root.join("demo/blank")).unwrap();
    fs::write(root.join("demo/docs/many.bin"), &data).unwrap();
    fs::write(root.join("demo/empty"), []).unwrap();
    data
}

fn read(path: &Path, dir: &Path, raw: &[u8]) {
    let p = Progress::default();
    let cat = inspect(path, "", &p).unwrap();
    let out = unpack(path, &cat, "", &Default::default(), Some(dir), &p)
        .unwrap()
        .unwrap();
    assert!(fs::read(out.join("demo/docs/many.bin")).unwrap() == raw);
    assert!(out.join("demo/blank").is_dir());
    assert_eq!(fs::metadata(out.join("demo/empty")).unwrap().len(), 0);
}

#[test]
#[ignore = "amitools 0.8.1 xdftool and xdfscan on PATH"]
fn amitools_exchange() {
    for (ext, fs_type) in [("adf", "DOS0"), ("hdf", "DOS1")] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let raw = source(root, if ext == "adf" { 700001 } else { 3000001 });
        let image = format!("ours.{ext}");
        let foreign = format!("foreign.{ext}");
        create(
            &[root.join("demo")],
            &root.join(&image),
            6,
            "",
            &Progress::default(),
        )
        .unwrap();
        let run = |tool: &str, args: &[&str]| {
            let result = Command::new(tool)
                .current_dir(root)
                .args(args)
                .output()
                .unwrap();
            let log = format!(
                "{}{}",
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr)
            );
            assert!(result.status.success(), "{args:?} {log}");
            log
        };
        let scan = run("xdfscan", &[&image]);
        assert!(scan.split_whitespace().any(|s| s == "ok"), "{scan}");
        run(
            "xdftool",
            &[&image, "read", "demo/docs/many.bin", "copy.bin"],
        );
        assert!(fs::read(root.join("copy.bin")).unwrap() == raw);
        let mut args = vec![foreign.as_str()];
        if ext == "hdf" {
            args.extend(["create", "chs=256,1,32", "+"]);
        }
        args.extend([
            "format",
            "Archive",
            fs_type,
            "+",
            "makedir",
            "demo",
            "+",
            "makedir",
            "demo/docs",
            "+",
            "makedir",
            "demo/blank",
            "+",
            "write",
            "copy.bin",
            "demo/docs/many.bin",
            "+",
            "write",
            "demo/empty",
            "demo/empty",
        ]);
        run("xdftool", &args);
        read(&root.join(&foreign), root, &raw);
        read(&root.join(&image), root, &raw);
    }
}

#[test]
fn extension_blocks_hash_chains_and_volumes() {
    for (ext, bytes) in [("adf", 488), ("hdf", 512)] {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        let p = Progress::default();
        let raw = source(r, 144 * bytes + 1);
        // 81 names must collide in a table of 72 buckets.
        for i in 0..81 {
            fs::write(r.join(format!("demo/docs/file{i}")), [i]).unwrap();
        }
        let path = r.join(format!("disk.{ext}"));
        let parts = create_volumes(&[r.join("demo")], &path, 6, "", 262144, &p).unwrap();
        read(&parts[0], r, &raw);
        let cat = inspect(&parts[0], "", &p).unwrap();
        assert_eq!(cat.entries.len(), 86);
        let out = unpack(&parts[0], &cat, "", &Default::default(), Some(r), &p)
            .unwrap()
            .unwrap();
        for i in 0..81 {
            assert_eq!(
                fs::read(out.join(format!("demo/docs/file{i}"))).unwrap(),
                [i]
            );
        }
        fs::remove_file(&parts[1]).unwrap();
        assert!(matches!(inspect(&parts[0], "", &p), Err(Error::Volume(2))));
    }
}

fn fix(block: &mut [u8]) {
    let sum = block
        .as_chunks::<4>()
        .0
        .iter()
        .fold(0u32, |a, v| a.wrapping_add(u32::from_be_bytes(*v)));
    let old = u32::from_be_bytes(block[20..24].try_into().unwrap());
    block[20..24].copy_from_slice(&old.wrapping_sub(sum).to_be_bytes());
}

#[test]
fn damage_names_and_capacity() {
    for (ext, blocks) in [("adf", 1760), ("hdf", 8192)] {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        let p = Progress::default();
        let path = r.join(format!("disk.{ext}"));
        let src = r.join("abc");
        let make = |s: &Path| create(&[s.to_path_buf()], &path, 6, "", &p);
        let long = r.join("x".repeat(31));
        fs::write(&long, []).unwrap();
        assert!(matches!(make(&long), Err(Error::AmigaName(_))));
        fs::File::create(&src)
            .unwrap()
            .set_len(blocks * 512)
            .unwrap();
        assert!(matches!(make(&src), Err(Error::Limit)));
        assert!(!path.exists());
        fs::write(&src, vec![7; 80000]).unwrap();
        make(&src).unwrap();
        let cat = inspect(&path, "", &p).unwrap();
        let good = fs::read(&path).unwrap();
        assert_eq!(good.len(), blocks as usize * 512);
        let check = |bad: &[u8]| {
            fs::write(&path, bad).unwrap();
            assert!(
                unpack(&path, &cat, "", &Default::default(), Some(r), &p).is_err(),
                "{ext} len {} changed byte {:?}",
                bad.len(),
                bad.iter().zip(&good).position(|(a, b)| a != b)
            );
            assert_eq!(fs::read_dir(r).unwrap().count(), 3);
        };
        // A flat HDF has no declared sector count. Dropping one unused
        // sector can leave its computed root unchanged. Test a partial
        // sector and loss of two full sectors (which shifts the root).
        check(&good[..good.len() - 1]);
        check(&good[..good.len() - if ext == "adf" { 512 } else { 1024 }]);
        let mut bad = good.clone();
        bad[good.len() / 2 + 24] ^= 1;
        check(&bad);
        let mut bad = good.clone();
        let header = &mut bad[1024..1536];
        header[433..436].copy_from_slice(b"../");
        fix(header);
        check(&bad);
        let mut bad = good.clone();
        let header = &mut bad[1024..1536];
        header[504..508].copy_from_slice(&2u32.to_be_bytes());
        fix(header);
        check(&bad);
        if ext == "adf" {
            let mut bad = good.clone();
            bad[1536 + 42] ^= 1;
            check(&bad);
        }
        fs::remove_file(&path).unwrap();
        p.cancel.store(true, Relaxed);
        assert!(make(&src).is_err());
        assert!(!path.exists());
    }
}
