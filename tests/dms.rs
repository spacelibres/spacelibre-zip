use spacelibre_zip::archive::{Error, Progress, create, create_volumes, inspect, unpack};
use std::{fs, path::Path, process::Command, sync::atomic::Ordering::Relaxed};
use unarc_rs::dms::DmsArchive;

fn data(n: usize) -> Vec<u8> {
    let mut x = 17u32;
    (0..n)
        .map(|i| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            match i / 32000 % 5 {
                0 => [0x90, 0x90, 0xff, 0, 0x90, 0, 1, 2, 3, 4][i % 10],
                1 => x as u8,
                2 => (x % 16) as u8,
                3 => ((i / 255) % 256) as u8,
                _ => b"Disk Masher / SpaceLibre ZIP\n"[i % 29],
            }
        })
        .collect()
}

fn external(dir: &Path, name: &str, image: &[u8]) {
    let exe = std::env::var_os("XDMS_BIN").unwrap_or_else(|| "xdms".into());
    let result = Command::new(exe)
        .current_dir(dir)
        .args(["u", name, "+check.adf"])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{name}: {} {}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    let output = dir.join("check.adf");
    assert!(fs::read(&output).unwrap() == image, "xDMS bytes for {name}");
    fs::remove_file(output).unwrap();
}

fn exchange(reference: bool) {
    let mut seen = [false; 5];
    for n in [161741, 1100001] {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let p = Progress::default();
        let dir = root.join("docs");
        fs::create_dir(&dir).unwrap();
        let raw = data(n);
        fs::write(dir.join("sample"), &raw).unwrap();
        fs::write(dir.join("empty"), []).unwrap();
        let mut baseline = vec![];
        let mut previous = u64::MAX;
        for (level, highest) in [(0, 0), (1, 1), (4, 2), (6, 3), (9, 4)] {
            let name = format!("level{level}.dms");
            let path = root.join(&name);
            create(std::slice::from_ref(&dir), &path, level, "", &p).unwrap();
            let bytes = fs::read(&path).unwrap();
            assert!(bytes.len() as u64 <= previous);
            previous = bytes.len() as u64;
            let archive = DmsArchive::open(&bytes[..], None).unwrap();
            let image = archive.image();
            assert_eq!(image.len(), if n > 900000 { 1802240 } else { 901120 });
            if level == 0 {
                baseline = image.to_vec();
            }
            assert!(image == baseline);
            let mut at = 56;
            for number in 0..80 {
                assert_eq!(&bytes[at..at + 4], &[b'T', b'R', 0, number]);
                let method = bytes[at + 13];
                assert!(method <= highest);
                seen[method as usize] = true;
                at += 20 + u16::from_be_bytes([bytes[at + 6], bytes[at + 7]]) as usize;
            }
            assert_eq!(at, bytes.len());
            assert_eq!(
                u32::from_be_bytes(bytes[20..24].try_into().unwrap()) as usize,
                at - 56 - 1600
            );
            let cat = inspect(&path, "", &p).unwrap();
            let out = unpack(&path, &cat, "", &Default::default(), Some(root), &p)
                .unwrap()
                .unwrap();
            assert!(fs::read(out.join("docs/sample")).unwrap() == raw);
            assert_eq!(fs::metadata(out.join("docs/empty")).unwrap().len(), 0);
            if reference {
                external(root, &name, image);
            }
        }
    }
    assert_eq!(seen, [true; 5]);
}

#[test]
fn levels_and_density() {
    exchange(false);
}

#[test]
#[ignore = "xDMS 1.3.2"]
fn xdms_exchange() {
    exchange(true);
}

#[test]
fn selection_cancel_and_missing_parts() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let p = Progress::default();
    let src = root.join("test");
    let skip = root.join("skip");
    fs::write(&src, data(120000)).unwrap();
    fs::write(&skip, b"x").unwrap();
    let parts = create_volumes(
        &[src.clone(), skip],
        &root.join("disk.dms"),
        9,
        "",
        8192,
        &p,
    )
    .unwrap();
    let cat = inspect(&parts[0], "", &p).unwrap();
    let out = unpack(&parts[0], &cat, "", &["test".into()].into(), Some(root), &p)
        .unwrap()
        .unwrap();
    assert!(fs::read(out.join("test")).unwrap() == data(120000));
    assert!(!out.join("skip").exists());
    fs::remove_file(&parts[1]).unwrap();
    assert!(matches!(inspect(&parts[0], "", &p), Err(Error::Volume(2))));
    let dst = root.join("new.dms");
    fs::File::create(&src).unwrap().set_len(1802240).unwrap();
    assert!(matches!(
        create(std::slice::from_ref(&src), &dst, 9, "", &p),
        Err(Error::Limit)
    ));
    assert!(!dst.exists());
    p.cancel.store(true, Relaxed);
    assert!(create(&[src], &dst, 6, "", &p).is_err());
    assert!(!dst.exists());
}

fn repair(bytes: &mut [u8]) {
    let start = 56;
    let data = &bytes[76..76 + 11264];
    let sum = data.iter().fold(0u16, |a, &b| a.wrapping_add(b as u16));
    let crc = crc16::State::<crc16::ARC>::calculate(data);
    bytes[start + 14..start + 16].copy_from_slice(&sum.to_be_bytes());
    bytes[start + 16..start + 18].copy_from_slice(&crc.to_be_bytes());
    let header = crc16::State::<crc16::ARC>::calculate(&bytes[start..start + 18]);
    bytes[start + 18..start + 20].copy_from_slice(&header.to_be_bytes());
}

#[test]
fn corrupt_and_unsafe_entries() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    let p = Progress::default();
    let path = r.join("disk.dms");
    let src = r.join("abc");
    fs::write(&src, b"abc").unwrap();
    create(&[src], &path, 0, "", &p).unwrap();
    let good = fs::read(&path).unwrap();
    let cat = inspect(&path, "", &p).unwrap();
    let check = |bad: &[u8]| {
        fs::write(&path, bad).unwrap();
        assert!(inspect(&path, "", &p).is_err());
        assert!(unpack(&path, &cat, "", &Default::default(), Some(r), &p).is_err());
        assert_eq!(fs::read_dir(r).unwrap().count(), 2);
    };
    for pos in [12, 58, 70, 80, good.len() - 1] {
        let mut bad = good.clone();
        bad[pos] ^= 1;
        check(&bad);
    }
    check(&good[..good.len() - 1]);
    check(&good[..good.len() - 11284]);
    let mut bad = good.clone();
    bad[69] = 99;
    repair(&mut bad);
    check(&bad);
    // Keep OFS and DMS checksums valid. The unsafe name must still be rejected.
    let mut bad = good.clone();
    let block = &mut bad[76 + 1024..76 + 1536];
    block[433..436].copy_from_slice(b"..\\");
    block[20..24].fill(0);
    let sum = block
        .as_chunks::<4>()
        .0
        .iter()
        .fold(0u32, |a, &v| a.wrapping_add(u32::from_be_bytes(v)));
    block[20..24].copy_from_slice(&sum.wrapping_neg().to_be_bytes());
    repair(&mut bad);
    check(&bad);
    let unknown = r.join("raw");
    fs::write(&unknown, good).unwrap();
    assert_eq!(inspect(&unknown, "", &p).unwrap().entries.len(), 1);
}
