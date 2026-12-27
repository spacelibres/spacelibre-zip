use spacelibre_zip::archive::{Error, Progress, create, create_volumes, inspect, unpack};
use std::{fs, path::Path, process::Command, sync::atomic::Ordering::Relaxed};

fn random(n: usize, mask: u8) -> Vec<u8> {
    let mut state = 49u32;
    (0..n)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as u8 & mask
        })
        .collect()
}

fn exchange(reference: bool) {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let dir = root.join("TEST");
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::create_dir_all(dir.join("blank")).unwrap();
    let mut cases = vec![
        vec![],
        vec![0],
        vec![255; 271],
        vec![0; 65000],
        b"AB".repeat(32000),
        random(131071, 255),
        random(102400, 7),
        b"compression - adaptive prefix codes and a sliding history\n".repeat(5000),
    ];
    for len in [
        1024, 32766, 32767, 32768, 32769, 32771, 65534, 65535, 65539, 65540, 100000,
    ] {
        cases.push((0..=255u8).cycle().take(len).collect());
    }
    for n in [255, 256, 257, 1023, 4095, 4096, 4097] {
        cases.push(random(n, 255).repeat(5));
    }
    for (i, bytes) in cases.iter().enumerate() {
        fs::write(dir.join(format!("sub/file-{i}.bin")), bytes).unwrap();
    }
    let p = Progress::default();
    let mut store = 0;
    for level in [0, 1, 6, 9] {
        let path = root.join(format!("level{level}.ace"));
        create(std::slice::from_ref(&dir), &path, level, "", &p).unwrap();
        let size = fs::metadata(&path).unwrap().len();
        if level == 0 {
            store = size;
        } else {
            assert!(size < store / 2);
        }
        let cat = inspect(&path, "", &p).unwrap();
        assert_eq!(cat.entries.len(), cases.len() + 3);
        let out = unpack(&path, &cat, "", &Default::default(), Some(root), &p)
            .unwrap()
            .unwrap();
        let check = |dest: &Path| {
            assert!(dest.join("TEST/blank").is_dir());
            for (i, data) in cases.iter().enumerate() {
                assert!(
                    fs::read(dest.join(format!("TEST/sub/file-{i}.bin"))).unwrap() == *data,
                    "level {level} case {i}"
                );
            }
        };
        check(&out);
        if reference {
            let foreign = root.join(format!("foreign{level}"));
            fs::create_dir(&foreign).unwrap();
            let output = Command::new(
                std::env::var_os("ACEFILE_BIN").unwrap_or_else(|| "acefile-unace".into()),
            )
            .args(["--batch", "--extract", "-d"])
            .arg(&foreign)
            .arg(&path)
            .output()
            .unwrap();
            assert!(
                output.status.success(),
                "{} {}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            check(&foreign);
        }
    }
}

#[test]
fn codes_and_block_boundaries() {
    exchange(false);
}

#[test]
#[ignore = "acefile-unace 0.6.14"]
fn independent_decode() {
    exchange(true);
}

#[test]
fn parts_names_cancellation_and_storage() {
    let temp = tempfile::tempdir().unwrap();
    let r = temp.path();
    let p = Progress::default();
    let raw = random(70000, 255);
    let src = r.join("random");
    let skip = r.join("other");
    fs::write(&src, &raw).unwrap();
    fs::write(&skip, b"skip").unwrap();
    let parts =
        create_volumes(&[src.clone(), skip], &r.join("parts.ace"), 6, "", 8192, &p).unwrap();
    let cat = inspect(&parts[0], "", &p).unwrap();
    let out = unpack(&parts[0], &cat, "", &["random".into()].into(), Some(r), &p)
        .unwrap()
        .unwrap();
    assert!(fs::read(out.join("random")).unwrap() == raw);
    assert!(!out.join("other").exists());
    fs::remove_file(&parts[1]).unwrap();
    assert!(matches!(inspect(&parts[0], "", &p), Err(Error::Volume(2))));
    let dst = r.join("file.ace");
    let make = |path: &Path| create(&[path.to_owned()], &dst, 6, "", &p);
    let unicode = r.join("文件");
    fs::write(&unicode, []).unwrap();
    assert!(matches!(make(&unicode), Err(Error::AceName(_))));
    assert!(!dst.exists());
    fs::File::create(&src)
        .unwrap()
        .set_len((256 << 20) + 1)
        .unwrap();
    assert!(matches!(make(&src), Err(Error::Limit)));
    assert!(!dst.exists());
    fs::File::create(&src)
        .unwrap()
        .set_len((16 << 20) + 1)
        .unwrap();
    make(&src).unwrap();
    assert_eq!(fs::read(&dst).unwrap()[57], 0);
    fs::remove_file(&dst).unwrap();
    p.cancel.store(true, Relaxed);
    assert!(make(&src).is_err());
    assert!(!dst.exists());
}

fn fix(bytes: &mut [u8], start: usize) {
    let n = u16::from_le_bytes([bytes[start + 2], bytes[start + 3]]) as usize;
    let crc = !crc32fast::hash(&bytes[start + 4..start + 4 + n]) as u16;
    bytes[start..start + 2].copy_from_slice(&crc.to_le_bytes());
}

#[test]
fn reject_damage_and_traversal() {
    let temp = tempfile::tempdir().unwrap();
    let r = temp.path();
    let src = r.join("abcde");
    let path = r.join("test.ace");
    let p = Progress::default();
    fs::write(&src, b"test sample".repeat(15000)).unwrap();
    create(&[src], &path, 9, "", &p).unwrap();
    let good = fs::read(&path).unwrap();
    let cat = inspect(&path, "", &p).unwrap();
    assert_eq!(good[57], 1);
    let check = |data: &[u8], header: bool| {
        fs::write(&path, data).unwrap();
        if header {
            assert!(inspect(&path, "", &p).is_err());
        }
        assert!(unpack(&path, &cat, "", &Default::default(), Some(r), &p).is_err());
        assert_eq!(fs::read_dir(r).unwrap().count(), 2);
    };
    for pos in [0, 2, 34, 55, 60, 66, 75] {
        let mut bytes = good.clone();
        bytes[pos] ^= 16;
        check(&bytes, pos < 70);
    }
    check(&good[..good.len() - 1], true);
    check(&[&good[..], &[0]].concat(), true);
    for (pos, patch) in [
        (65, &b"..\\ab"[..]),
        (65, b"C:\\ab"),
        (63, &[255, 255]),
        (37, &[255; 4]),
    ] {
        let mut bytes = good.clone();
        bytes[pos..pos + patch.len()].copy_from_slice(patch);
        fix(&mut bytes, 30);
        check(&bytes, true);
    }
    let mut crc = good.clone();
    crc[53] ^= 1;
    fix(&mut crc, 30);
    check(&crc, false);
    let other = r.join("probe");
    fs::write(&other, good).unwrap();
    assert_eq!(inspect(&other, "", &p).unwrap().entries.len(), 1);
}
