use encoding_rs::MACINTOSH;
use spacelibre_zip::archive::{Progress, create, create_volumes, inspect, unpack};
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
