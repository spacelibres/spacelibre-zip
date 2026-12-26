use spacelibre_zip::archive::{Error, Progress, create, create_volumes, inspect, unpack};
use std::{fs, io::Cursor, sync::atomic::Ordering::Relaxed};
use unarc_rs::sq::sq_archive::SqArchive;

#[test]
fn independent_decode_and_magic_detection() {
    let all: Vec<_> = (0..=255u8).collect();
    let skew: Vec<_> = (0..20).flat_map(|i| [i, 42].repeat(1 << i)).collect();
    for raw in [
        Vec::new(),
        vec![0x90],
        vec![42],
        b"123456789".to_vec(),
        all.repeat(256),
        [vec![0x90; 256], vec![0; 255], vec![1; 254], vec![9; 65537]].concat(),
        skew,
        b"long non-uniform text".repeat(210000),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("Demo.txt");
        let path = tmp.path().join("test.sq");
        fs::write(&src, &raw).unwrap();
        let p = Progress::default();
        create(&[src], &path, 6, "", &p).unwrap();
        assert_eq!(p.bytes.load(Relaxed), raw.len() as u64);
        let wire = fs::read(&path).unwrap();
        assert_eq!(&wire[..2], &[0x76, 0xff]);
        assert_eq!(&wire[4..13], b"Demo.txt\0");
        if raw.is_empty() {
            assert_eq!(&wire[13..], &[0, 0]);
        }
        if raw == b"123456789" {
            assert_eq!(wire[2..4], 477u16.to_le_bytes());
        }
        if raw.len() == 65536 {
            assert_eq!(wire[13..15], 256u16.to_le_bytes());
        }
        let mut reader = SqArchive::new(Cursor::new(wire)).unwrap();
        let h = reader.get_next_entry().unwrap().unwrap();
        assert_eq!(h.name, "Demo.txt");
        assert!(reader.read(&h).unwrap() == raw);
        let renamed = path.with_extension("tqt");
        fs::rename(path, &renamed).unwrap();
        let cat = inspect(&renamed, "", &p).unwrap();
        assert_eq!(cat.entries.len(), 1);
        assert_eq!(cat.size, raw.len() as u64);
        let out = unpack(
            &renamed,
            &cat,
            "",
            &Default::default(),
            Some(tmp.path()),
            &p,
        )
        .unwrap()
        .unwrap();
        assert!(fs::read(out.join("Demo.txt")).unwrap() == raw);
    }
}

fn stream(name: &str, sum: u16, nodes: &[[i16; 2]], bits: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0x76, 0xff];
    bytes.extend(sum.to_le_bytes());
    bytes.extend(name.as_bytes());
    bytes.push(0);
    bytes.extend((nodes.len() as u16).to_le_bytes());
    for &v in nodes.iter().flatten() {
        bytes.extend(v.to_le_bytes());
    }
    bytes.extend(bits);
    bytes
}

#[test]
fn record_padding_checksum_eof_and_tree_validation() {
    let tmp = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let path = tmp.path().join("input.qqq");
    let ok = [[-66, -257]];
    let good = stream("a", 65, &ok, &[2]); // bit 0 = A, bit 1 = stop
    for pad in [0, 0x1a] {
        let mut bytes = good.clone();
        bytes.resize(128, pad);
        fs::write(&path, &bytes).unwrap();
        let cat = inspect(&path, "", &p).unwrap();
        assert_eq!(cat.size, 1);
        fs::write(&path, stream("a", 64, &ok, &[2])).unwrap();
        let parent = tmp.path().join(format!("restore{pad}"));
        fs::create_dir(&parent).unwrap();
        assert!(unpack(&path, &cat, "", &Default::default(), Some(&parent), &p).is_err());
        assert_eq!(fs::read_dir(parent).unwrap().count(), 0);
    }
    let mut stamped = good.clone();
    stamped.extend_from_slice(&[0x77, 0xff, 0xb0, 0x58, 0x0d, 0xb9, 0x34, 0x11]);
    fs::write(&path, &stamped).unwrap();
    assert_eq!(inspect(&path, "", &p).unwrap().size, 1);
    *stamped.last_mut().unwrap() ^= 1;
    fs::write(&path, &stamped).unwrap();
    assert!(inspect(&path, "", &p).is_err());
    for len in 0..good.len() {
        fs::write(&path, &good[..len]).unwrap();
        assert!(inspect(&path, "", &p).is_err(), "prefix {len}");
    }
    for (i, bytes) in [
        stream("../bad", 65, &ok, &[2]),
        stream("C:\\bad", 65, &ok, &[2]),
        stream("NUL", 65, &ok, &[2]),
        stream("a", 0, &[[-1, -257]], &[0]), // no stop, checksum still zero
        stream("a", 0, &[[0, -257]], &[1]),
        stream("a", 0, &[[1, -257]], &[1]),
        stream("a", 0, &[[-1, -2]], &[0]),
        stream("a", 0, &[[-257, -257]], &[1]),
        stream("a", 0, &[[i16::MIN, -257]], &[1]),
        stream("a", 0, &[[-145, -257]], &[2]), // dangling run marker
        stream("a", 0, &[[1, -257], [-145, -3]], &[0b11000]), // count before literal
        stream("a", 0, &[[-1, -257], [-2, -3]], &[1]),
        stream("a", 0, &[[0, 0]; 257], &[]),
        stream("a", 65, &ok, &[2, 0x41]),
        stream("a", 0, &[], &[0x42]),
        stream(&"x".repeat(4097), 0, &[], &[]),
    ]
    .into_iter()
    .enumerate()
    {
        fs::write(&path, bytes).unwrap();
        assert!(inspect(&path, "", &p).is_err(), "bad stream {i}");
    }
}

#[test]
fn single_file_policy_parts_and_limits() {
    let t = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let src = t.path().join("note.bin");
    let raw: Vec<_> = (0..=255u8).cycle().take(20000).collect();
    fs::write(&src, &raw).unwrap();
    let inputs = std::slice::from_ref(&src);
    let dst = t.path().join("test.sq");
    let parts = create_volumes(inputs, &dst, 6, "", 4096, &p).unwrap();
    let cat = inspect(&parts[0], "", &p).unwrap();
    let output = unpack(
        &parts[0],
        &cat,
        "",
        &["note.bin".to_string()].into(),
        Some(t.path()),
        &p,
    )
    .unwrap()
    .unwrap();
    assert_eq!(fs::read(output.join("note.bin")).unwrap(), raw);
    fs::remove_file(&parts[1]).unwrap();
    assert!(inspect(&parts[0], "", &p).is_err());
    let rejected = t.path().join("rejected.sq");
    for name in ["demo.sq2", "demo.qqq"] {
        assert!(create(inputs, &t.path().join(name), 6, "", &p).is_err());
    }
    let long = t.path().join("too-long-name");
    fs::write(&long, []).unwrap();
    assert!(matches!(
        create(std::slice::from_ref(&long), &rejected, 6, "", &p),
        Err(Error::SqName(_))
    ));
    assert!(matches!(
        create(&[src.clone(), long], &rejected, 6, "", &p),
        Err(Error::SingleFile)
    ));
    assert!(create(&[output], &rejected, 6, "", &p).is_err());
    assert!(create(inputs, &rejected, 6, "secret", &p).is_err());
    fs::File::create(&src)
        .unwrap()
        .set_len((256 << 20) + 1)
        .unwrap();
    assert!(matches!(
        create(inputs, &rejected, 6, "", &p),
        Err(Error::Limit)
    ));
    p.cancel.store(true, Relaxed);
    assert!(matches!(
        create(inputs, &rejected, 6, "", &p),
        Err(Error::Cancelled)
    ));
    assert!(!rejected.exists());
}
