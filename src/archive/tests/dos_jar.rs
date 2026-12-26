use super::*;

fn extract(input: &Path, parent: &Path, selected: &[&str]) -> Result<PathBuf> {
    let p = Progress::default();
    let cat = inspect(input, "", &p)?;
    assert!(cat.entries.iter().all(|e| e.packed.is_none()));
    let selected = selected.iter().map(|s| s.to_string()).collect();
    unpack(input, &cat, "", &selected, Some(parent), &p)?.ok_or(Error::Changed)
}

#[test]
fn jar32_presets() -> Result<()> {
    let fixtures = unarc_fixtures();
    let license = fs::read(fixtures.parent().unwrap().join("LICENSE"))?;
    let jar = fixtures.join("jar");
    let root = tempfile::tempdir()?;
    let mut delta = Vec::new();
    for i in 0..4000u16 {
        delta.extend((i * 2).to_le_bytes());
        delta.extend((i * 3).to_le_bytes());
    }
    let wide = "The quick brown fox jumps over the lazy dog.\r\n"
        .repeat(60)
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    for n in 1..=4 {
        let dest = extract(&jar.join(format!("license_m{n}.j")), root.path(), &[])?;
        assert_eq!(fs::read(dest.join("LICENSE"))?, license);
        let path = jar.join(format!("multi_m{n}.j"));
        assert_eq!(inspect(&path, "", &Progress::default())?.entries.len(), 9);
        let dest = extract(&path, root.path(), &[])?;
        assert!(dest.join("SUB").is_dir());
        assert!(fs::read(dest.join("EMPTY"))?.is_empty());
        assert_eq!(
            fs::read(dest.join("HELLO.TXT"))?,
            b"Hello, world!\r\nThis is a test.\r\n".repeat(20)
        );
        assert_eq!(fs::read(dest.join("LARGE.TXT"))?, license.repeat(24));
        assert_eq!(
            fs::read(dest.join("SUB/NESTED.TXT"))?,
            b"Nested file\n".repeat(80)
        );
        assert_eq!(fs::read(dest.join("DELTA.BIN"))?, delta);
        assert_eq!(fs::read(dest.join("WIDE.TXT"))?, wide);
        assert_eq!(
            fs::read(dest.join("RANDOM.BIN"))?,
            fs::read(jar.join("random.bin"))?
        );
        assert_eq!(
            fs::read(dest.join("BINARY.DAT"))?,
            (0..=255u8).collect::<Vec<_>>().repeat(4)
        );
    }
    let dest = extract(&jar.join("test.j"), root.path(), &[])?;
    for name in ["A", "B", "AA", "BB"] {
        assert_eq!(
            fs::read_to_string(dest.join(name))?,
            format!("{}\r\n", name.to_lowercase())
        );
    }
    Ok(())
}

#[test]
fn solid_blocks_and_probe() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("renamed");
    fs::copy(unarc_fixtures().join("jar/two_blocks.j"), &path)?;
    let dest = extract(&path, root.path(), &["SECOND.TXT"])?;
    assert_eq!(
        fs::read(dest.join("SECOND.TXT"))?,
        b"Second solid block: the file index starts at zero again.\n"
    );
    assert!(!dest.join("FIRST.TXT").exists());
    assert!(extract(&path, root.path(), &["../SECOND.TXT"]).is_err());
    assert!(!root.path().join("SECOND.TXT").exists());
    assert_eq!(format(Path::new("java.jar")).unwrap().kind, Kind::Zip);
    assert!(!format(Path::new("dos.j")).unwrap().writable());
    Ok(())
}

#[test]
fn invalid_packets_and_trailers() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("bad.j");
    let bytes = fs::read(unarc_fixtures().join("jar/multi_m2.j"))?;
    fs::write(&path, &bytes)?;
    let p = Progress::default();
    let cat = inspect(&path, "", &p)?;
    let dir = 64 + u32::from_le_bytes(bytes[32..36].try_into().unwrap()) as usize;
    let mut cases = vec![
        bytes[..bytes.len() - 1].to_vec(),
        [&bytes[..], &[0]].concat(),
    ];
    // First and continuation packets in the file stream and the directory.
    for (at, mask) in [
        (0, 1),
        (72, 4),
        (72 + 363, 4),
        (dir + 8, 4),
        (dir + 8 + 363, 4),
        (bytes.len() - 1, 1),
        (70, 0x80),
        (71, 0x80),
    ] {
        let mut bad = bytes.clone();
        bad[at] ^= mask;
        cases.push(bad);
    }
    for bad in cases {
        fs::write(&path, bad)?;
        assert!(inspect(&path, "", &p).is_err());
        assert!(unpack(&path, &cat, "", &HashSet::new(), Some(root.path()), &p).is_err());
        assert_eq!(fs::read_dir(root.path())?.count(), 1);
    }
    File::create(&path)?.set_len((256 << 20) + 1)?;
    assert!(matches!(inspect(&path, "", &p), Err(Error::Limit)));
    Ok(())
}
