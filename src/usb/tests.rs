use super::*;
use std::io::{Cursor, SeekFrom};

#[test]
fn readback_and_partial_last_chunk() {
    let mut disk = tempfile::tempfile().unwrap();
    disk.write_all(&vec![0xab; CHUNK + 1024]).unwrap();
    let mut data = vec![0x1d; CHUNK + 512];
    data[CHUNK] = 0x23;
    let len = data.len() as u64;
    let p = Progress::default();
    transfer(&mut &data[..], &mut disk, len, &p, File::sync_all).unwrap();
    assert_eq!(p.total.load(Relaxed), len * 2);
    assert_eq!(p.bytes.load(Relaxed), len * 2);
    disk.rewind().unwrap();
    let mut result = vec![];
    disk.read_to_end(&mut result).unwrap();
    assert_eq!(result[..len as usize], data);
    assert_eq!(&result[len as usize..], &[0xab; 512]);
}
#[test]
fn corrupted_media_and_short_source_are_not_success() {
    let mut disk = tempfile::tempfile().unwrap();
    let result = transfer(
        &mut &[7; 1024][..],
        &mut disk,
        1024,
        &Progress::default(),
        |mut d| {
            d.seek(SeekFrom::Start(513))?;
            d.write_all(&[1])
        },
    );
    assert!(matches!(result, Err(Error::Changed)));
    assert!(
        transfer(
            &mut &[0; 511][..],
            &mut disk,
            512,
            &Progress::default(),
            File::sync_all
        )
        .is_err()
    );
    assert!(
        transfer(
            &mut &[0; 512][..],
            &mut disk,
            512,
            &Progress::default(),
            |_| Err(reject())
        )
        .is_err()
    );
}
#[test]
fn cancel_before_write_or_readback() {
    let p = Progress::default();
    let mut disk = tempfile::tempfile().unwrap();
    p.cancel.store(true, Relaxed);
    assert!(matches!(
        transfer(
            &mut Cursor::new([1; 512]),
            &mut disk,
            512,
            &p,
            File::sync_all
        ),
        Err(Error::Cancelled)
    ));
    assert_eq!(disk.metadata().unwrap().len(), 0);
    p.cancel.store(false, Relaxed);
    assert!(matches!(
        transfer(&mut Cursor::new([1; 512]), &mut disk, 512, &p, |_| {
            p.cancel.store(true, Relaxed);
            Ok(())
        }),
        Err(Error::Cancelled)
    ));
}
#[test]
fn target_and_capacity_must_match() {
    let d = Device {
        id: "X:".into(),
        model: "Test".into(),
        size: 4096,
        identity: "sample".into(),
    };
    assert!(confirm(&d, "X:", 4096));
    for (id, n) in [
        ("", 512),
        ("X", 512),
        ("X:", 0),
        ("X:", 8192),
        ("X:", 17),
        ("Y:", 512),
    ] {
        assert!(!confirm(&d, id, n))
    }
    assert!(!confirm(
        &Device {
            identity: String::new(),
            ..d
        },
        "X:",
        512
    ));
}
#[test]
fn ordinary_iso_is_still_extractable_but_cannot_be_written() {
    use crate::archive;
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("docs.iso");
    let file = tmp.path().join("hello.txt");
    std::fs::write(&file, "hello world").unwrap();
    archive::create(&[file], &path, 0, "", &Progress::default()).unwrap();
    assert_eq!(optical::identify(&path), Some(optical::Image::Iso));
    assert!(Source::open(&path).is_err());
    let other = path.with_extension("unknown");
    std::fs::rename(path, &other).unwrap();
    let catalog = archive::inspect(&other, "", &Progress::default()).unwrap();
    let output = archive::unpack(
        &other,
        &catalog,
        "",
        &Default::default(),
        Some(tmp.path()),
        &Progress::default(),
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        std::fs::read(output.join("hello.txt")).unwrap(),
        b"hello world"
    );
}
