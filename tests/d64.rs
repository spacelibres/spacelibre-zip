use spacelibre_zip::archive::{Error, Progress, create, create_volumes, inspect, unpack};
use std::{fs, io::Cursor, sync::atomic::Ordering::Relaxed};
use unarc_rs::d64::D64Archive;

const BAM: usize = 91392;
const DIR: usize = BAM + 256;
const IMAGE: usize = 174848;

#[test]
fn independent_reader_all_slots_and_block_boundaries() {
    let t = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let data: Vec<_> = (0..145)
        .map(|i| {
            let ext = ["seq", "prg", "usr"][i % 3];
            let name = format!("ITEM-{i}.{ext}");
            let n = [0, 1, 253, 254, 255, 508, 509, 900][i % 8];
            let bytes: Vec<_> = (0u8..=255).cycle().skip(i).take(n).collect();
            let path = t.path().join(&name);
            fs::write(&path, &bytes).unwrap();
            (name, bytes, path)
        })
        .collect();
    let inputs: Vec<_> = data.iter().map(|(_, _, p)| p.clone()).collect();
    let path = t.path().join("sample.d64");
    assert!(matches!(
        create(&inputs, &path, 6, "", &p),
        Err(Error::Limit)
    ));
    assert!(!path.exists());
    create(&inputs[..144], &path, 6, "", &p).unwrap();
    let raw = fs::read(&path).unwrap();
    assert_eq!(raw.len(), IMAGE);
    assert_eq!(raw[BAM + 4 * 18], 0);
    assert_eq!(&raw[DIR..DIR + 2], &[18, 4]);
    assert!(D64Archive::probe(&mut Cursor::new(&raw)).unwrap());
    let mut other = D64Archive::new(Cursor::new(&raw)).unwrap();
    assert_eq!(other.disk_name(), "SPACELIBRE ZIP");
    assert_eq!(other.tracks(), 35);
    let mut used = 0usize;
    for (name, bytes, _) in &data[..144] {
        let h = other.get_next_entry().unwrap().unwrap();
        assert_eq!(&h.name, name);
        assert!(h.is_closed());
        let count = bytes.len().div_ceil(254).max(1);
        assert_eq!(h.blocks as usize, count);
        assert!(other.read(&h).unwrap() == *bytes);
        used += count;
    }
    assert!(other.get_next_entry().unwrap().is_none());
    let free: usize = (1..=35).map(|track| raw[BAM + 4 * track] as usize).sum();
    assert_eq!(used + free, 664);
    let cat = inspect(&path, "", &p).unwrap();
    assert_eq!(cat.entries.len(), 144);
    assert_eq!(cat.size, p.bytes.load(Relaxed));
    let dir = unpack(
        &path,
        &cat,
        "",
        &["ITEM-0.seq".to_string(), "ITEM-143.usr".to_string()].into(),
        Some(t.path()),
        &p,
    )
    .unwrap()
    .unwrap();
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
    for i in [0, 143] {
        assert_eq!(fs::read(dir.join(&data[i].0)).unwrap(), data[i].1);
    }
}

#[test]
fn capacity_including_last_sector_and_missing_volume() {
    let t = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let file = t.path().join("FULL.seq");
    let inputs = std::slice::from_ref(&file);
    let dest = t.path().join("disk.d64");
    let raw: Vec<_> = (0..=255u8).cycle().take(254 * 664).collect();
    fs::write(&file, &raw).unwrap();
    let parts = create_volumes(inputs, &dest, 6, "", 16384, &p).unwrap();
    let cat = inspect(&parts[0], "", &p).unwrap();
    let dir = unpack(&parts[0], &cat, "", &Default::default(), Some(t.path()), &p)
        .unwrap()
        .unwrap();
    assert!(fs::read(dir.join("FULL.seq")).unwrap() == raw);
    fs::remove_file(&parts[1]).unwrap();
    assert!(inspect(&parts[0], "", &p).is_err());
    let dest = t.path().join("bad.d64");
    fs::write(&file, vec![0; raw.len() + 1]).unwrap();
    assert!(matches!(
        create(inputs, &dest, 6, "", &p),
        Err(Error::Limit)
    ));
    fs::write(&file, [0]).unwrap();
    for name in [
        "HELLO.bin",
        "demo.prg",
        "X.PRG",
        "X.rel",
        "AB_C.usr",
        "A2345678901234567.seq",
    ] {
        let input = t.path().join(name);
        fs::write(&input, []).unwrap();
        assert!(matches!(
            create(&[input], &dest, 6, "", &p),
            Err(Error::D64Name(_))
        ));
    }
    let other = t.path().join("FULL.usr");
    fs::write(&other, []).unwrap();
    assert!(matches!(
        create(&[file.clone(), other], &dest, 6, "", &p),
        Err(Error::Duplicate(_))
    ));
    assert!(matches!(
        create(&[dir], &dest, 6, "", &p),
        Err(Error::FlatOnly)
    ));
    assert!(create(inputs, &dest, 6, "password", &p).is_err());
    p.cancel.store(true, Relaxed);
    assert!(matches!(
        create(inputs, &dest, 6, "", &p),
        Err(Error::Cancelled)
    ));
    assert!(!dest.exists());
}

#[test]
fn bad_maps_chains_devices_and_sector_errors_fail_closed() {
    let t = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let path = t.path().join("test.d64");
    let a = t.path().join("AAA.prg");
    let b = t.path().join("BBB.seq");
    fs::write(&a, [1, 8, 0]).unwrap();
    fs::write(&b, [1; 508]).unwrap();
    create(&[a, b], &path, 6, "", &p).unwrap();
    let disk = fs::read(&path).unwrap();
    let first = 16 * 21 * 256; // 17/0
    let out = t.path().join("out");
    fs::create_dir(&out).unwrap();
    for sectors in [683, 768, 802] {
        let mut image = disk.clone();
        image.resize(sectors * 256, 0);
        image.resize(sectors * 257, 1);
        fs::write(&path, &image).unwrap();
        let cat = inspect(&path, "", &p).unwrap();
        assert_eq!(cat.entries.len(), 2);
        image[sectors * 256] = 2;
        fs::write(&path, image).unwrap();
        assert!(inspect(&path, "", &p).is_err());
    }
    fs::write(&path, &disk).unwrap();
    let cat = inspect(&path, "", &p).unwrap();
    for case in 0..12 {
        let mut img = disk.clone();
        match case {
            0 => img[DIR..DIR + 2].copy_from_slice(&[18, 1]),
            1 => img[first..first + 2].copy_from_slice(&[17, 0]),
            2 => img[first..first + 2].copy_from_slice(&[18, 1]),
            3 => img[DIR + 35..DIR + 37].copy_from_slice(&[17, 0]),
            4 => img[BAM + 4] ^= 1,
            5 => {
                img[BAM + 68] += 1;
                img[BAM + 69] |= 1;
            }
            6 => img[first + 1] = 0,
            7 => img[DIR + 5..DIR + 8].copy_from_slice(b"NUL"),
            8 => img[DIR + 3] = 99,
            9 => img[DIR + 2] &= 0x7f,
            10 => img[DIR + 4] = 25,
            _ => img.truncate(IMAGE - 1),
        }
        fs::write(&path, img).unwrap();
        assert!(inspect(&path, "", &p).is_err(), "accepted {case}");
        assert!(unpack(&path, &cat, "", &Default::default(), Some(&out), &p).is_err());
        assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
    }
}
