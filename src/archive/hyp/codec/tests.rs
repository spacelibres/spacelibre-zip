use super::*;
use unarc_rs::hyp::hyp_archive::HypArchive;

#[test]
fn carry_and_history() -> Result<()> {
    let mut out = Output::default();
    out.put(FULL as u16, 13)?;
    let mut first = Model::new(FULL, 0x25)?;
    let mut expected = Vec::new();
    for at in START..FULL {
        let byte = (at % 251) as u8;
        first.emit(at, byte as usize, &mut out)?;
        expected.push(byte);
    }
    // The first block retains its last 1350 literals. Re-use the last
    // two from the compacted table as one pair in the following block.
    let begin = START + 1350;
    out.put((begin + 1) as u16, 13)?;
    Model::new(begin + 1, 0x25)?.emit(begin, begin - 1, &mut out)?;
    expected.extend_from_within(expected.len() - 2..);
    out.put(START as u16, 13)?;
    out.bits.finish(&mut out.bytes)?;
    let p = Progress::default();
    assert_eq!(decode(&out.bytes, 0x25, expected.len(), &p)?, expected);
    let mut raw = b"\x1aHP\x25".to_vec();
    raw.extend((out.bytes.len() as u32).to_le_bytes());
    raw.extend((expected.len() as u32).to_le_bytes());
    raw.extend([0; 4]);
    let mut sum = Checksum::default();
    sum.update(&out.bytes);
    raw.extend(sum.0.to_le_bytes());
    raw.extend(b"\x20\x01A");
    raw.extend(&out.bytes);
    let mut ar = HypArchive::new(io::Cursor::new(raw)).unwrap();
    let e = ar.get_next_entry().unwrap().unwrap();
    assert_eq!(ar.read(&e).unwrap(), expected);
    Ok(())
}

#[test]
fn corrupt_phrases_and_expansion_bounds() -> Result<()> {
    let p = Progress::default();
    let mut invalid = Output::default();
    invalid.put(256, 13)?;
    Model::new(256, 0x25)?.tree.emit(8, &mut invalid)?;
    invalid.put(255, 13)?;
    invalid.bits.finish(&mut invalid.bytes)?;
    assert!(decode(&invalid.bytes, 0x25, 1, &p).is_err());
    let bytes = encode(&vec![0; 50000], &p)?;
    assert!(bytes.len() < 500);
    for n in 0..bytes.len() {
        assert!(decode(&bytes[..n], 0x25, 50000, &p).is_err());
    }
    for n in [0, 1, 49999, 50001] {
        assert!(decode(&bytes, 0x25, n, &p).is_err());
    }
    let mut extra = bytes;
    extra.push(0);
    assert!(decode(&extra, 0x25, 50000, &p).is_err());
    Ok(())
}
