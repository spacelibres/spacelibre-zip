use spacelibre_zip::archive::{Error, Progress, create, create_volumes, inspect, unpack};
use std::{fs, io::Cursor, sync::atomic::Ordering::Relaxed};
use unarc_rs::zoo::zoo_archive::ZooArchive;

fn number(b: &[u8]) -> usize {
    u32::from_le_bytes(b[..4].try_into().unwrap()) as usize
}

#[test]
fn type_two_chain_with_directory_and_payload_checksums() {
    let t = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let literal: Vec<_> = (0..=255u8).collect();
    let data = [
        vec![],
        literal.clone(),
        literal.repeat(512),
        b"lzh test".repeat(3000),
    ];
    let files: Vec<_> = data
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let path = t.path().join(format!("Member-{i}.bin"));
            fs::write(&path, b).unwrap();
            path
        })
        .collect();
    for (level, expect) in [(0, 0), (1, 1), (6, 2), (9, 2)] {
        let dst = t.path().join(format!("level{level}.zoo"));
        p.bytes.store(0, Relaxed);
        create(&files, &dst, level, "", &p).unwrap();
        let bytes = fs::read(&dst).unwrap();
        assert_eq!(
            p.bytes.load(Relaxed),
            data.iter().map(|b| b.len() as u64).sum::<u64>()
        );
        assert_eq!(&bytes[..18], b"ZOO 2.10 Archive.\x1a");
        let mut pos = number(&bytes[24..]);
        assert_eq!(pos, 42);
        let mut other = ZooArchive::new(Cursor::new(&bytes)).unwrap();
        let cat = inspect(&dst, "", &p).unwrap();
        assert_eq!(cat.entries.len(), data.len());
        let dir = unpack(&dst, &cat, "", &Default::default(), Some(t.path()), &p)
            .unwrap()
            .unwrap();
        for (i, raw) in data.iter().enumerate() {
            let record = &bytes[pos..];
            assert_eq!(record[5], if i < 2 { 0 } else { expect });
            let mut rec = record[..66].to_vec();
            rec[54..56].fill(0);
            assert_eq!(
                record[54..56],
                crc16::State::<crc16::ARC>::calculate(&rec).to_le_bytes()
            );
            let offset = number(&record[10..]);
            assert_eq!(offset, pos + 71);
            assert_eq!(&record[66..71], b"@)#(\0");
            pos = number(&record[6..]);
            assert_eq!(pos, offset + number(&record[24..]));
            let h = other.get_next_entry().unwrap().unwrap();
            assert_eq!(h.name, format!("Member-{i}.bin"));
            assert!(other.read(&h).unwrap() == *raw);
            assert!(fs::read(dir.join(h.name)).unwrap() == *raw);
        }
        assert_eq!(pos + 56, bytes.len());
        assert_eq!(bytes[pos + 54..], [0xfc, 0x83]);
        assert!(other.get_next_entry().unwrap().is_none());
    }
}

#[test]
fn malformed_chain_and_bad_name_fail_closed() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let p = Progress::default();
    let src = root.join("a.bin");
    fs::write(&src, b"lzh test".repeat(3000)).unwrap();
    let path = root.join("a.zoo");
    create(std::slice::from_ref(&src), &path, 6, "", &p).unwrap();
    let original = fs::read(&path).unwrap();
    let out = root.join("out");
    fs::create_dir(&out).unwrap();
    for case in 0..6 {
        let mut b = original.clone();
        match case {
            0 => b[42 + 18] ^= 1,
            1 => b[48..52].copy_from_slice(&42u32.to_le_bytes()),
            2 => b[52..56].fill(255),
            3 => b[80..88].copy_from_slice(b"../x.txt"),
            4 => b[47] = 3,
            _ => b.truncate(b.len() - 57),
        }
        fs::write(&path, b).unwrap();
        let result = inspect(&path, "", &p)
            .and_then(|cat| unpack(&path, &cat, "", &Default::default(), Some(&out), &p));
        assert!(result.is_err(), "accepted {case}");
        assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
        assert!(!root.join("x.txt").exists());
    }
    let rejected = root.join("new.zoo");
    let file = root.join("too-long-name");
    fs::write(&file, b"").unwrap();
    assert!(matches!(
        create(&[file], &rejected, 6, "", &p),
        Err(Error::ZooName(_))
    ));
    assert!(matches!(
        create(&[out], &rejected, 6, "", &p),
        Err(Error::FlatOnly)
    ));
    assert!(create(std::slice::from_ref(&src), &rejected, 6, "secret", &p).is_err());
    fs::File::create(&src)
        .unwrap()
        .set_len((256 << 20) + 1)
        .unwrap();
    assert!(matches!(
        create(&[src], &rejected, 6, "", &p),
        Err(Error::Limit)
    ));
    assert!(!rejected.exists());
}

#[test]
fn numbered_parts_and_lh5_size_boundary() {
    let t = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let src = t.path().join("block");
    let raw: Vec<_> = (0u8..=255).cycle().take((4 << 20) + 1).collect();
    fs::write(&src, &raw).unwrap();
    for (level, method) in [(6, 1), (9, 2)] {
        let parts = create_volumes(
            std::slice::from_ref(&src),
            &t.path().join(format!("large{level}.zoo")),
            level,
            "",
            4096,
            &p,
        )
        .unwrap();
        assert_eq!(fs::read(&parts[0]).unwrap()[47], method);
        let cat = inspect(&parts[0], "", &p).unwrap();
        let dir = unpack(
            &parts[0],
            &cat,
            "",
            &["block".to_string()].into(),
            Some(t.path()),
            &p,
        )
        .unwrap()
        .unwrap();
        assert!(fs::read(dir.join("block")).unwrap() == raw);
        fs::remove_file(&parts[1]).unwrap();
        assert!(inspect(&parts[0], "", &p).is_err());
    }
}
