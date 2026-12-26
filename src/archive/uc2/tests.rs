use super::*;

#[test]
fn ultra_vectors() -> Result<()> {
    let p = Progress::default();
    assert_eq!(checksum(b"123456789"), 0xad63);
    assert_eq!(ultra::encode(b"A", &p)?, [0xbf, 0xa0, 1, 0x7a, 0, 0]);
    assert_eq!(ultra::encode(&[], &p)?, [0, 0]);
    let empty_dir = ultra::decode(&[9, 0xb2, 0xcf, 0xd2, 0x80, 0xde, 0, 0x40], ZERO, 22, &p)?;
    assert_eq!(checksum(&empty_dir), 0xa55e);
    assert_eq!(empty_dir.len(), 22);
    let dictionary = supermaster(&p)?;
    assert_eq!(
        ultra::decode(
            &[
                0xea, 0xbe, 0xd8, 0x38, 0xec, 1, 0xf7, 0xeb, 0x10, 0xa0, 0, 0
            ],
            &dictionary,
            512,
            &p
        )?,
        ZERO
    );
    for n in [
        3, 10, 11, 26, 27, 90, 91, 154, 155, 666, 667, 2714, 2715, 32760, 32761, 70000,
    ] {
        let bytes = vec![23; n + 1];
        let packed = ultra::encode(&bytes, &p)?;
        assert_eq!(ultra::decode(&packed, ZERO, n + 1, &p)?, bytes);
        assert!(ultra::decode(&packed, ZERO, n, &p).is_err());
        assert!(ultra::decode(&packed[..packed.len() - 2], ZERO, n + 1, &p).is_err());
    }
    assert!(ultra::decode(&[255; 64], ZERO, 1024, &p).is_err());
    assert!(ultra::decode(&ultra::dictionary_stream()?, ZERO, 49152, &p).is_err());
    Ok(())
}

// Recompute the checksum so the reader must actually validate the records.
#[test]
fn unsafe_records() -> Result<()> {
    let p = Progress::default();
    let root = tempfile::tempdir()?;
    let input = root.path().join("A.TXT");
    fs::write(&input, b"original")?;
    let path = root.path().join("bad.uc2");
    create(&[input], &path, 6, "", &p)?;
    let (dir, end) = directory(&mut File::open(&path)?, &p)?;
    for (pos, value) in [
        (10, &b"../B    TXT"[..]),
        (10, b"NUL     TXT"),
        (10, b"C:\\B    TXT"),
        (43, &0u32.to_le_bytes()),
        (23, &u32::MAX.to_le_bytes()),
        (35, &99u32.to_le_bytes()),
        (39, &2u32.to_le_bytes()),
    ] {
        let mut d = dir[..dir.len() - 22].to_vec();
        d[pos..pos + value.len()].copy_from_slice(value);
        let mut f = File::options().write(true).open(&path)?;
        f.set_len(end as u64)?;
        f.seek(SeekFrom::End(0))?;
        finish(&mut f, d, &p)?;
        drop(f);
        assert!(inspect(&path, "", &p).is_err(), "{pos}");
    }
    Ok(())
}
