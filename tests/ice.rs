use spacelibre_zip::archive::{Error, Progress, create, create_volumes, inspect, unpack};
use std::{fs, sync::atomic::Ordering::Relaxed};
use unarc_rs::ice::IceArchive;

fn noise(len: usize) -> Vec<u8> {
    let mut x = 0xabcdu32;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

#[test]
fn lh1_external_decoder_and_chunk_boundaries() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let p = Progress::default();
    let src = root.join("中文.bin");
    for n in [
        0, 1, 2, 3, 60, 61, 4095, 4096, 4097, 32768, 65535, 65536, 65537, 131072, 500000,
    ] {
        let mut data = noise(n);
        if n >= 65535 {
            data.extend_from_within(n - 4096..);
            data.extend(b"123456789".repeat(30000));
            data.extend_from_within(..n);
        }
        fs::write(&src, &data).unwrap();
        let archive = root.join(format!("sample{n}.dat.ice"));
        create(std::slice::from_ref(&src), &archive, 6, "", &p).unwrap();
        let mut reader = IceArchive::new(fs::File::open(&archive).unwrap()).unwrap();
        assert_eq!(reader.original_size() as usize, data.len());
        assert!(reader.read().unwrap() == data);
        let cat = inspect(&archive, "", &p).unwrap();
        assert_eq!(cat.entries.len(), 1);
        let name = format!("sample{n}.dat");
        assert_eq!(cat.entries[0].name, name);
        let out = unpack(&archive, &cat, "", &Default::default(), Some(root), &p)
            .unwrap()
            .unwrap();
        assert!(fs::read(out.join(name)).unwrap() == data);
        assert!(!out.join("中文.bin").exists());
    }
}

#[test]
fn rejects_wrong_sizes_bad_padding_and_missing_volumes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let src = root.join("DEMO");
    let p = Progress::default();
    let data = vec![b'X'; 2000000];
    fs::write(&src, &data).unwrap();
    let archive = root.join("DEMO.ice");
    create(std::slice::from_ref(&src), &archive, 6, "", &p).unwrap();
    let cat = inspect(&archive, "", &p).unwrap();
    let good = fs::read(&archive).unwrap();
    assert!(good.len() < data.len() / 10);
    for n in [0, 1, 2, 3, 4, good.len() / 2, good.len() - 1] {
        fs::write(&archive, &good[..n]).unwrap();
        assert!(inspect(&archive, "", &p).is_err());
    }
    for size in [0u32, 1, 1999999, 2000001, u32::MAX] {
        let mut bad = good.clone();
        bad[..4].copy_from_slice(&size.to_le_bytes());
        fs::write(&archive, bad).unwrap();
        assert!(inspect(&archive, "", &p).is_err());
        assert!(unpack(&archive, &cat, "", &Default::default(), Some(root), &p).is_err());
        assert_eq!(fs::read_dir(root).unwrap().count(), 2);
    }
    let mut extra = good.clone();
    extra.push(0);
    fs::write(&archive, extra).unwrap();
    assert!(inspect(&archive, "", &p).is_err());
    // A single A uses nine bits. The low bit is padding.
    let single = root.join("single.ice");
    fs::write(&src, b"A").unwrap();
    create(std::slice::from_ref(&src), &single, 6, "", &p).unwrap();
    let mut raw = fs::read(&single).unwrap();
    assert_eq!(raw.len(), 6);
    *raw.last_mut().unwrap() |= 1;
    fs::write(&single, raw).unwrap();
    assert!(inspect(&single, "", &p).is_err());
    fs::write(&src, noise(90000)).unwrap();
    let parts = create_volumes(&[src], &root.join("part.bin.ice"), 6, "", 8192, &p).unwrap();
    let cat = inspect(&parts[0], "", &p).unwrap();
    assert_eq!(cat.entries[0].name, "part.bin");
    unpack(&parts[0], &cat, "", &Default::default(), None, &p).unwrap();
    fs::remove_file(&parts[1]).unwrap();
    assert!(matches!(inspect(&parts[0], "", &p), Err(Error::Volume(2))));
}

#[test]
fn single_file_size_limit_and_cancellation() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let p = Progress::default();
    let dest = root.join("test.ice");
    let big = root.join("big");
    fs::File::create(&big)
        .unwrap()
        .set_len((256 << 20) + 1)
        .unwrap();
    let small = root.join("small");
    fs::write(&small, b"x").unwrap();
    assert!(matches!(
        create(std::slice::from_ref(&big), &dest, 6, "", &p),
        Err(Error::Limit)
    ));
    assert!(matches!(
        create(&[big, small.clone()], &dest, 6, "", &p),
        Err(Error::SingleFile)
    ));
    p.cancel.store(true, Relaxed);
    assert!(create(&[small], &dest, 6, "", &p).is_err());
    assert!(!dest.exists());
}
