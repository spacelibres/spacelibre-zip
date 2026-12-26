use spacelibre_zip::archive::{Progress, create, inspect, unpack};
use std::{
    fs,
    io::{Cursor, Read},
};

#[test]
fn independent_floppy_decoders_and_failures() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let dir = root.join("files");
    fs::create_dir_all(dir.join("empty")).unwrap();
    let p = Progress::default();
    let mut data: Vec<_> = (0..=255u8).cycle().take(22703).collect();
    data[1024..2048].fill(0xe5);
    fs::write(dir.join("hello.txt"), &data).unwrap();
    for ext in ["img", "msa", "imd"] {
        let path = root.join(format!("disk.{ext}"));
        create(std::slice::from_ref(&dir), &path, 6, "", &p).unwrap();
        let bytes = fs::read(&path).unwrap();
        let raw = match ext {
            "msa" => dsk_floppy::msa::decode_msa_bytes(&bytes).unwrap(),
            "imd" => {
                let image = dsk_floppy::imd::decode_imd_bytes(&bytes).unwrap();
                assert!(image.faults.is_empty());
                image.image
            }
            _ => bytes.clone(),
        };
        assert_eq!(
            raw.len(),
            if ext == "msa" {
                720 * 1024
            } else {
                1440 * 1024
            }
        );
        if ext != "img" {
            assert!(bytes.len() < raw.len());
        }
        let fat = fatfs::FileSystem::new(Cursor::new(raw), fatfs::FsOptions::new()).unwrap();
        assert_eq!(fat.fat_type(), fatfs::FatType::Fat12);
        let mut restored = vec![];
        fat.root_dir()
            .open_file("files/hello.txt")
            .unwrap()
            .read_to_end(&mut restored)
            .unwrap();
        assert!(restored == data);
        let cat = inspect(&path, "", &p).unwrap();
        let extracted = unpack(&path, &cat, "", &Default::default(), Some(root), &p)
            .unwrap()
            .unwrap();
        assert!(extracted.join("files/empty").is_dir());
        assert!(fs::read(extracted.join("files/hello.txt")).unwrap() == data);
        if ext != "img" {
            fs::write(&path, &bytes[..bytes.len() - 1]).unwrap();
            assert!(inspect(&path, "", &p).is_err());
            let mut bad = bytes;
            if ext == "imd" {
                let at = bad.iter().position(|&b| b == 26).unwrap() + 1 + 5 + 18;
                bad[at] = 5; // data error
            } else {
                bad[10..16].copy_from_slice(&[0, 4, 0xe5, 0, 0xff, 0xff]);
            }
            fs::write(&path, bad).unwrap();
            assert!(inspect(&path, "", &p).is_err());
        }
    }
    let output = root.join("full.msa");
    fs::write(dir.join("hello.txt"), vec![0; 720 * 1024]).unwrap();
    assert!(create(&[dir], &output, 6, "", &p).is_err());
    assert!(!output.exists());
}
#[test]
fn foreign_msa_over_existing_pc_image() {
    let t = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let path = t.path().join("external.msa");
    let input = t.path().join("dir.bin");
    fs::write(&input, b"portable").unwrap();
    let img = t.path().join("disk.img");
    create(&[input], &img, 6, "", &p).unwrap();
    let raw = fs::read(img).unwrap();
    let encoded = dsk_floppy::msa::encode_msa_bytes(
        dsk_floppy::msa::MsaHeader {
            sectors_per_track: 18,
            sides: 1,
            start_track: 0,
            end_track: 79,
        },
        &raw,
    )
    .unwrap();
    fs::write(&path, encoded).unwrap();
    let cat = inspect(&path, "", &p).unwrap();
    let dir = unpack(&path, &cat, "", &Default::default(), Some(t.path()), &p)
        .unwrap()
        .unwrap();
    assert_eq!(fs::read(dir.join("dir.bin")).unwrap(), b"portable");
}
