use spacelibre_zip::archive::{Error, Progress, create, create_volumes, inspect, unpack};
use std::{fs, path::Path, process::Command, sync::atomic::Ordering::Relaxed};

fn noise(n: usize) -> Vec<u8> {
    let mut x = 27u32;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

// Order-two de Bruijn sequence. Without a repeated pair the encoder
// cannot break the literal run by inserting a valid back-reference.
fn distinct_pairs() -> Vec<u8> {
    let mut data = Vec::new();
    for a in 0..=255u8 {
        data.push(a);
        for b in a.saturating_add(1)..=255 {
            if b > a {
                data.extend([a, b]);
            }
        }
    }
    data
}

fn check(root: &Path, path: &Path, raw: &[u8]) {
    let p = Progress::default();
    let cat = inspect(path, "", &p).unwrap();
    assert_eq!(cat.entries.len(), 1);
    assert_eq!(cat.size, raw.len() as u64);
    let dest = unpack(path, &cat, "", &Default::default(), Some(root), &p)
        .unwrap()
        .unwrap();
    assert!(fs::read(dest.join(&cat.entries[0].name)).unwrap() == raw);
}

const OLD: &[u8] = b"A\xa0\0\0\0\0\0\0\x01Ice!";
const WORD: &[u8] = b"Ice!\0\0\0\x11\0\0\0\x01A\x90\0\0\0";
const PICTURE: &[u8] = &[
    73, 67, 69, 33, 0, 0, 0, 24, 0, 0, 0, 8, 0, 0, 1, 23, 45, 67, 89, 101, 122, 255, 227, 240,
];
const PLANES: &[u8] = &[0x74, 0x40, 0xbb, 0x61, 0xf2, 0x91, 0xbd, 0x57];

#[test]
fn word_streams_picture_and_probe() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    for (name, data, expected) in [
        ("v0.pi9", OLD, &b"A"[..]),
        ("v1.pi9", WORD, b"A"),
        ("planes.ice", PICTURE, PLANES),
        ("unknown", PICTURE, PLANES),
    ] {
        let path = root.join(name);
        fs::write(&path, data).unwrap();
        check(root, &path, expected);
    }
}

fn exchange(reference: bool) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let src = root.join("source");
    let p = Progress::default();
    let unique = distinct_pairs();
    let mut cases: Vec<Vec<u8>> = [
        1, 2, 3, 4, 5, 7, 8, 9, 10, 14, 15, 16, 269, 270, 271, 33036, 33037,
    ]
    .iter()
    .map(|&n| unique[..n].to_vec())
    .collect();
    cases.extend([
        noise(300000),
        vec![13; 80000],
        b"abc".repeat(64000),
        (0..=255u8).cycle().take(78000).collect(),
        b"abab".to_vec(),
        b"abbaaaabaaabbba".to_vec(),
    ]);
    for (i, raw) in cases.iter().enumerate() {
        fs::write(&src, raw).unwrap();
        let path = root.join(format!("check{i}.pi9"));
        create(std::slice::from_ref(&src), &path, 6, "", &p).unwrap();
        check(root, &path, raw);
        if reference {
            verify(&path, &src);
        }
    }
}

fn verify(path: &Path, src: &Path) {
    let tool =
        std::env::var_os("ANCIENT_BIN").expect("set ANCIENT_BIN to the absolute path of Ancient");
    let result = Command::new(tool)
        .arg("v")
        .arg(path)
        .arg(src)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{path:?} {} {}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
#[ignore = "temisu/ancient v2.3.0"]
fn ancient_exchange() {
    exchange(true);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("manual.pi9");
    let src = dir.path().join("manual.raw");
    for (packed, data) in [(OLD, &b"A"[..]), (WORD, b"A"), (PICTURE, PLANES)] {
        fs::write(&path, packed).unwrap();
        fs::write(&src, data).unwrap();
        verify(&path, &src);
    }
}

#[test]
fn literal_cascades_and_matches() {
    exchange(false);
}

#[test]
fn malformed_runs_bounds_and_parts() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let p = Progress::default();
    let src = root.join("source");
    let path = root.join("check.pi9");
    let unique = distinct_pairs();
    for raw in [&[][..], &unique[..33038]] {
        fs::write(&src, raw).unwrap();
        assert!(matches!(
            create(std::slice::from_ref(&src), &path, 6, "", &p),
            Err(Error::PackIceRun)
        ));
        assert!(!path.exists());
    }
    fs::File::create(&src)
        .unwrap()
        .set_len((32 << 20) + 1)
        .unwrap();
    assert!(matches!(
        create(std::slice::from_ref(&src), &path, 6, "", &p),
        Err(Error::Limit)
    ));
    fs::write(&src, vec![2; 200000]).unwrap();
    create(std::slice::from_ref(&src), &path, 6, "", &p).unwrap();
    let cat = inspect(&path, "", &p).unwrap();
    let good = fs::read(&path).unwrap();
    assert!(good.len() < 2000);
    let mut cases = vec![
        good[..good.len() - 1].to_vec(),
        [good.as_slice(), &[0]].concat(),
    ];
    for pos in [0, 5, 8] {
        let mut bytes = good.clone();
        bytes[pos] ^= 128;
        cases.push(bytes);
    }
    let mut no_anchor = good.clone();
    *no_anchor.last_mut().unwrap() = 0;
    cases.push(no_anchor);
    cases.push(b"ICE!\0\0\0\x0d\0\0\0\x01\x40".to_vec());
    for bad in cases {
        fs::write(&path, bad).unwrap();
        assert!(inspect(&path, "", &p).is_err());
        assert!(unpack(&path, &cat, "", &Default::default(), Some(root), &p).is_err());
        assert_eq!(fs::read_dir(root).unwrap().count(), 2);
    }
    fs::write(&src, noise(200000)).unwrap();
    let paths = create_volumes(
        std::slice::from_ref(&src),
        &root.join("parts.pi9"),
        6,
        "",
        8192,
        &p,
    )
    .unwrap();
    check(root, &paths[0], &noise(200000));
    fs::remove_file(&paths[1]).unwrap();
    assert!(matches!(inspect(&paths[0], "", &p), Err(Error::Volume(2))));
    p.cancel.store(true, Relaxed);
    assert!(create(&[src], &root.join("cancel.pi9"), 6, "", &p).is_err());
}
