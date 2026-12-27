use encoding_rs::MACINTOSH;
use spacelibre_zip::archive::{
    Error, Progress, create, create_cpt_forks, create_volumes, inspect, unpack,
};
use std::{fs, path::Path, process::Command};

fn exchange(path: &Path) {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    let p = Progress::default();
    let catalog = inspect(path, "", &p).unwrap_or_else(|e| panic!("{path:?} listing {e:?}"));
    let dest = unpack(path, &catalog, "", &Default::default(), Some(r), &p)
        .unwrap_or_else(|e| panic!("{path:?} unpack {e:?}"))
        .unwrap();
    let result = Command::new(std::env::var_os("APPLE_REFERENCE").unwrap())
        .arg(path)
        .arg(r)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{path:?} {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let lines = String::from_utf8(result.stdout).unwrap();
    assert_eq!(lines.lines().count(), catalog.entries.len());
    for (i, (entry, line)) in catalog.entries.iter().zip(lines.lines()).enumerate() {
        let mut fields = line.splitn(3, ' ');
        assert_eq!(entry.dir.to_string(), fields.next().unwrap());
        let resource = fields.next() == Some("true");
        let name: Vec<u8> = serde_json::from_str(fields.next().unwrap()).unwrap();
        let mut expected = MACINTOSH.decode_without_bom_handling(&name).0.into_owned();
        if resource {
            expected.push_str(".rsrc");
        }
        assert_eq!(entry.name, expected);
        let f = dest.join(&entry.name);
        if entry.dir {
            assert!(f.is_dir())
        } else {
            assert!(
                fs::read(&f).unwrap() == fs::read(r.join(i.to_string())).unwrap(),
                "{f:?}"
            );
        }
    }
    println!(
        "{path:?}: {} entries, {} bytes",
        catalog.entries.len(),
        catalog.size
    );
}

#[test]
#[ignore = "requires CPT_FIXTURES and APPLE_REFERENCE"]
fn independent_compact_pro() {
    let base = std::path::PathBuf::from(std::env::var_os("CPT_FIXTURES").unwrap());
    use sha2::{Digest, Sha256};
    for record in include_str!("compact-pro.sha256").lines() {
        let (digest, name) = record.split_once("  ").unwrap();
        let expected = (0..64)
            .step_by(2)
            .map(|i| u8::from_str_radix(&digest[i..i + 2], 16).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            Sha256::digest(fs::read(base.join(name)).unwrap()).as_slice(),
            expected
        );
    }
    // This original distribution contains a Finder icon name ending in CR.
    assert!(matches!(
        inspect(&base.join("FRED.CPT"), "", &Progress::default()),
        Err(spacelibre_zip::archive::Error::Unsafe(_))
    ));
    for sample in [
        "Deep Thoughts Quotes.cpt",
        "Misc Quotes.cpt",
        "giffer.cpt",
        "GFCNVRTR.CPT",
        "sgnews02.cpt",
        "h2dla250.cpt",
    ] {
        exchange(&base.join(sample));
    }
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    // A data-only selection must still validate the combined CRC and the resource fork.
    let both = r.join("both.cpt");
    let mut sample = fs::read(base.join("sgnews02.cpt")).unwrap();
    fs::write(&both, &sample).unwrap();
    let p = Progress::default();
    let cat = inspect(&both, "", &p).unwrap();
    let selected = ["SGNews0294.image".to_owned()].into();
    assert!(unpack(&both, &cat, "", &selected, None, &p).is_ok());
    sample[128 + 8] = 255; // illegal Huffman table in the resource fork
    fs::write(&both, sample).unwrap();
    assert!(unpack(&both, &cat, "", &selected, Some(r), &p).is_err());
    assert!(!r.join("both").exists());
    let mut inputs = Vec::new();
    for (i, b) in [
        vec![],
        vec![0x81],
        vec![0x81; 600],
        vec![0x82; 600],
        vec![0x81, 0x82, 0x81, 0x82, 0x81],
        (0..=255).cycle().take(65537).collect(),
    ]
    .into_iter()
    .enumerate()
    {
        let f = r.join(format!("échantillon{i}"));
        fs::write(&f, b).unwrap();
        inputs.push(f);
    }
    let path = r.join("written.cpt");
    create(&inputs, &path, 6, "", &Progress::default()).unwrap();
    exchange(&path);
    let tree = tree_fixture(r);
    let tail = r.join("Last");
    fs::write(&tail, b"end").unwrap();
    let nested = r.join("tree.cpt");
    create_cpt_forks(&[tree.clone(), tail.clone()], &nested, None, &p).unwrap();
    exchange(&nested);
    let ordinary = r.join("ordinary.cpt");
    create(&[tree, tail], &ordinary, 6, "", &p).unwrap();
    exchange(&ordinary);
}

fn tree_fixture(root: &Path) -> std::path::PathBuf {
    let tree = root.join("Docs");
    fs::create_dir_all(tree.join("Art/Icons/Empty")).unwrap();
    fs::create_dir_all(tree.join("Art2")).unwrap();
    fs::write(tree.join("Art/Icons/Logo"), b"pixels").unwrap();
    fs::write(tree.join("Art/Icons/Logo.rsrc"), b"resource").unwrap();
    fs::write(tree.join("Art/Paper"), b"plain").unwrap();
    fs::write(tree.join("Art2/Paper"), b"another").unwrap();
    fs::write(tree.join("Art2/Paper.rsrc"), vec![42; 65536]).unwrap();
    fs::write(tree.join("Résumé"), []).unwrap();
    tree
}

#[test]
fn nested_directories_count_records_not_forks() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    let tree = tree_fixture(r);
    let other = r.join("Last");
    fs::write(&other, b"tail").unwrap();
    let file = r.join("paired.cpt");
    let p = Progress::default();
    create_cpt_forks(&[tree.clone(), other.clone()], &file, None, &p).unwrap();
    let cat = inspect(&file, "", &p).unwrap();
    let raw = fs::read(&file).unwrap();
    let pos = u32::from_be_bytes(raw[4..8].try_into().unwrap()) as usize;
    // Docs contains eight records, two of which have a second fork.
    assert_eq!(cat.entries.len(), 12);
    assert_eq!(&raw[pos + 4..pos + 14], b"\x00\x0a\x00\x84Docs\x00\x08");
    assert_eq!(&raw[pos + 14..pos + 20], b"\x83Art\x00\x04");
    let out = unpack(
        &file,
        &cat,
        "",
        &["Docs/Art".to_owned()].into(),
        Some(r),
        &p,
    )
    .unwrap()
    .unwrap();
    assert!(out.join("Docs/Art/Icons/Empty").is_dir());
    assert_eq!(
        fs::read(out.join("Docs/Art/Icons/Logo.rsrc")).unwrap(),
        b"resource"
    );
    assert_eq!(
        fs::read(out.join("Docs/Art/Icons/Logo")).unwrap(),
        b"pixels"
    );
    assert!(!out.join("Docs/Art2").exists());
    assert!(!out.join("Last").exists());
    let all = unpack(&file, &cat, "", &Default::default(), Some(r), &p)
        .unwrap()
        .unwrap();
    assert_eq!(fs::read(all.join("Last")).unwrap(), b"tail");
    assert_eq!(
        fs::read(all.join("Docs/Art2/Paper.rsrc")).unwrap(),
        vec![42; 65536]
    );
    assert_eq!(fs::metadata(all.join("Docs/Résumé")).unwrap().len(), 0);
    let ordinary = r.join("ordinary.cpt");
    create(&[tree, other], &ordinary, 6, "", &p).unwrap();
    let bytes = fs::read(ordinary).unwrap();
    let offset = u32::from_be_bytes(bytes[4..8].try_into().unwrap()) as usize;
    assert_eq!(&bytes[offset + 4..offset + 6], &12u16.to_be_bytes());
    for (at, patch) in [
        (pos + 12, &[0xff, 0xff][..]),
        (pos + 18, &[0, 8]),
        (pos + 8, b"../x"),
    ] {
        let mut broken = raw.clone();
        broken[at..at + patch.len()].copy_from_slice(patch);
        let crc = !crc32fast::hash(&broken[pos + 4..]);
        broken[pos..pos + 4].copy_from_slice(&crc.to_be_bytes());
        fs::write(&file, broken).unwrap();
        assert!(inspect(&file, "", &p).is_err());
        assert!(unpack(&file, &cat, "", &Default::default(), Some(r), &p).is_err());
    }
}

#[test]
fn pairs_are_exact_nonempty_and_never_inferred() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    let data = r.join("Guide");
    let fork = r.join("Guide.rsrc");
    let ambiguous = r.join("Guide.rsrc.rsrc");
    let other = r.join("other/Guide.rsrc");
    fs::create_dir(r.join("other")).unwrap();
    fs::write(&data, b"data").unwrap();
    for path in [&fork, &ambiguous, &other] {
        fs::write(path, b"fork").unwrap();
    }
    let p = Progress::default();
    let file = r.join("pair.cpt");
    for bad in [
        vec![fork.clone()],
        vec![data.clone(), other],
        vec![data.clone(), fork.clone(), ambiguous],
    ] {
        assert!(matches!(
            create_cpt_forks(&bad, &file, None, &p),
            Err(Error::CptFork)
        ));
        assert!(!file.exists());
    }
    let inputs = [fork.clone(), data.clone()];
    for empty in [&data, &fork] {
        fs::write(empty, []).unwrap();
        assert!(matches!(
            create_cpt_forks(&inputs, &file, None, &p),
            Err(Error::CptFork)
        ));
        assert!(!file.exists());
        fs::write(empty, b"nonempty").unwrap();
    }
    let one = r.join("one.cpt");
    create_cpt_forks(&[data], &one, None, &p).unwrap();
    assert_eq!(inspect(&one, "", &p).unwrap().entries.len(), 1);
    create_cpt_forks(&inputs, &file, None, &p).unwrap();
    let cat = inspect(&file, "", &p).unwrap();
    let mut bytes = fs::read(&file).unwrap();
    bytes[8] ^= 1;
    fs::write(&file, bytes).unwrap();
    assert!(unpack(&file, &cat, "", &["Guide".to_owned()].into(), Some(r), &p).is_err());
    assert!(!r.join("pair").exists());
}

#[test]
fn limits_apply_to_components_and_combined_fork_sizes() {
    let root = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let folder = root.path().join("x".repeat(31));
    fs::create_dir(&folder).unwrap();
    let data = folder.join("y".repeat(31));
    let fork = folder.join(format!("{}.rsrc", "y".repeat(31)));
    fs::write(&data, b"x").unwrap();
    fs::write(&fork, b"y").unwrap();
    let file = root.path().join("guide.cpt");
    create_cpt_forks(std::slice::from_ref(&folder), &file, None, &p).unwrap();
    let cat = inspect(&file, "", &p).unwrap();
    assert_eq!(cat.entries.len(), 3);
    assert!(unpack(&file, &cat, "", &Default::default(), None, &p).is_ok());
    let bad = root.path().join("bad.cpt");
    // In ordinary mode the full sidecar name would exceed the 31-byte limit.
    assert!(matches!(
        create(std::slice::from_ref(&folder), &bad, 0, "", &p),
        Err(Error::MacName(_))
    ));
    fs::OpenOptions::new()
        .write(true)
        .open(&data)
        .unwrap()
        .set_len(64 << 20)
        .unwrap();
    assert!(matches!(
        create_cpt_forks(&[folder], &bad, None, &p),
        Err(Error::Limit)
    ));
    assert!(!bad.exists());
}

#[test]
fn split_select_and_detect_changes() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    let p = Progress::default();
    let a = r.join("first");
    let b = r.join("second");
    fs::write(&a, vec![42; 65536]).unwrap();
    let bytes = (0..=255u8).cycle().take(16385).collect::<Vec<_>>();
    fs::write(&b, &bytes).unwrap();
    let parts =
        create_volumes(&[a.clone(), b.clone()], &r.join("out.cpt"), 6, "", 4096, &p).unwrap();
    assert!(parts.len() > 2);
    let cat = inspect(&parts[0], "", &p).unwrap();
    // 257 full 255-byte runs, then one literal.
    assert_eq!(
        cat.entries
            .iter()
            .find(|e| e.name == "first")
            .unwrap()
            .packed,
        Some(1029)
    );
    let out = unpack(
        &parts[0],
        &cat,
        "",
        &["second".to_string()].into(),
        Some(r),
        &p,
    )
    .unwrap()
    .unwrap();
    assert_eq!(fs::read(out.join("second")).unwrap(), bytes);
    assert!(!out.join("first").exists());
    let file = r.join("damaged.cpt");
    create(&[a, b], &file, 6, "", &p).unwrap();
    let good = fs::read(&file).unwrap();
    let pos = u32::from_be_bytes(good[4..8].try_into().unwrap()) as usize;
    let cat = inspect(&file, "", &p).unwrap();
    let mut bad = good.clone();
    bad[8] ^= 1;
    fs::write(&file, &bad).unwrap();
    assert!(unpack(&file, &cat, "", &Default::default(), Some(r), &p).is_err());
    assert!(!r.join("damaged").exists());
    bad = good.clone();
    bad[pos] ^= 1;
    fs::write(&file, &bad).unwrap();
    assert!(inspect(&file, "", &p).is_err());
    let meta = pos + 8 + 5;
    for (at, patch) in [
        (pos + 8, b"../xx".as_slice()),
        (meta + 28, &[1]),
        (meta + 1, &[0xff; 4]),
        (meta + 33, &[0xff; 4]),
        (meta + 45 + 7 + 1, &8u32.to_be_bytes()[..]),
    ] {
        let mut corrupted = good.clone();
        corrupted[at..at + patch.len()].copy_from_slice(patch);
        let crc = !crc32fast::hash(&corrupted[pos + 4..]);
        corrupted[pos..pos + 4].copy_from_slice(&crc.to_be_bytes());
        fs::write(&file, corrupted).unwrap();
        assert!(inspect(&file, "", &p).is_err(), "{at}");
    }
    fs::write(&file, &good[..good.len() - 1]).unwrap();
    assert!(inspect(&file, "", &p).is_err());
}
