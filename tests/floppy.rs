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
    for ext in ["img", "msa", "imd", "d88", "td0", "cqm"] {
        let path = root.join(format!("disk.{ext}"));
        create(std::slice::from_ref(&dir), &path, 6, "", &p).unwrap();
        let bytes = fs::read(&path).unwrap();
        let raw = match ext {
            "d88" => dsk_floppy::d88::decode_d88_bytes(&bytes).unwrap(),
            "td0" => {
                let d = dsk_floppy::td0::decode_td0_bytes(&bytes).unwrap();
                assert!(d.faults.is_empty() && d.notes.is_empty());
                d.image
            }
            "cqm" => {
                let d = dsk_floppy::cqm::decode_cqm_bytes(&bytes).unwrap();
                assert!(d.crc_ok);
                d.image
            }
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
            if matches!(ext, "msa" | "d88" | "td0" | "cqm") {
                720 * 1024
            } else {
                1440 * 1024
            }
        );
        if ext == "d88" {
            assert_eq!(bytes.len(), 688 + 80 * 2 * 9 * (512 + 16));
        } else if ext != "img" {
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
            if ext == "cqm" {
                bad[92] ^= 1;
                bad[132] = 0;
                bad[132] = bad[..132]
                    .iter()
                    .copied()
                    .fold(0u8, u8::wrapping_add)
                    .wrapping_neg();
            } else if ext == "td0" {
                bad[21] ^= 1;
            } else if ext == "d88" {
                bad[688 + 8] = 0xb0;
            } else if ext == "imd" {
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
fn teledisk_levels_exchange_and_damage() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let input = root.join("data.bin");
    let mut data = vec![0u8; 200_000];
    // Cross the adaptive tree's rebuild threshold repeatedly and exercise
    // incompressible sectors, overlapping copies and repeated byte pairs.
    let mut state = 0x5421a738u32;
    for byte in &mut data[..125_000] {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        *byte = state as u8;
    }
    for (i, byte) in data[125_000..].iter_mut().enumerate() {
        *byte = if i % 31 < 16 { 0x5a } else { (i % 31) as u8 };
    }
    fs::write(&input, &data).unwrap();
    let p = Progress::default();
    let mut sizes = vec![];
    for level in [0, 1, 6, 9] {
        let ar = root.join(format!("disk{level}.td0"));
        create(std::slice::from_ref(&input), &ar, level, "", &p).unwrap();
        let bytes = fs::read(&ar).unwrap();
        sizes.push(bytes.len());
        assert_eq!(&bytes[..2], if level == 9 { b"td" } else { b"TD" });
        let disk = dsk_floppy::td0::decode_td0_bytes(&bytes).unwrap();
        assert!(disk.faults.is_empty() && disk.notes.is_empty());
        let fat = fatfs::FileSystem::new(Cursor::new(disk.image), fatfs::FsOptions::new()).unwrap();
        let mut read = Vec::new();
        fat.root_dir()
            .open_file("data.bin")
            .unwrap()
            .read_to_end(&mut read)
            .unwrap();
        assert!(read == data);
        let cat = inspect(&ar, "", &p).unwrap();
        let out = unpack(&ar, &cat, "", &Default::default(), Some(root), &p)
            .unwrap()
            .unwrap();
        assert!(fs::read(out.join("data.bin")).unwrap() == data);
        if level != 9 {
            continue;
        }
        for end in [12, 13, bytes.len() / 2, bytes.len() - 1] {
            fs::write(&ar, &bytes[..end]).unwrap();
            assert!(inspect(&ar, "", &p).is_err());
        }
        for at in [10, 12, 1000] {
            let mut bad = bytes.clone();
            bad[at] ^= 1;
            fs::write(&ar, bad).unwrap();
            assert!(inspect(&ar, "", &p).is_err());
        }
        let mut extra = bytes;
        extra.push(0);
        fs::write(&ar, extra).unwrap();
        assert!(unpack(&ar, &cat, "", &Default::default(), Some(root), &p).is_err());
        assert!(!root.join("disk9 (1)").exists());
    }
    assert!(sizes.windows(2).all(|w| w[1] < w[0]), "{sizes:?}");
    let parts =
        spacelibre_zip::archive::create_volumes(&[input], &root.join("set.td0"), 9, "", 65536, &p)
            .unwrap();
    assert!(parts.len() > 1);
    let cat = inspect(&parts[0], "", &p).unwrap();
    let out = unpack(&parts[0], &cat, "", &Default::default(), Some(root), &p)
        .unwrap()
        .unwrap();
    assert!(fs::read(out.join("data.bin")).unwrap() == data);
    fs::remove_file(&parts[1]).unwrap();
    assert!(inspect(&parts[0], "", &p).is_err());
}

#[test]
fn independent_d88_interleaving_and_rejections() {
    use dsk_floppy::d88::{D88Media, encode_d88_bytes};
    let t = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let path = t.path().join("external.d88");
    let img = t.path().join("disk.img");
    let input = t.path().join("dir.bin");
    let data = b"portable".repeat(1000);
    fs::write(&input, &data).unwrap();
    create(&[input], &img, 6, "", &p).unwrap();
    let raw = fs::read(img).unwrap();
    let mut encoded = encode_d88_bytes(&raw, 80, 2, 18, 512, D88Media::Dd2hd).unwrap();
    const START: usize = 688;
    const SECTOR: usize = 528;
    encoded[START..START + 2 * SECTOR].rotate_left(SECTOR);
    fs::write(&path, &encoded).unwrap();
    let cat = inspect(&path, "", &p).unwrap();
    let dir = unpack(&path, &cat, "", &Default::default(), Some(t.path()), &p)
        .unwrap()
        .unwrap();
    assert_eq!(fs::read(dir.join("dir.bin")).unwrap(), data);
    for (pos, value) in [
        (32, 0),
        (36, 0),
        (START, 1),
        (START + 1, 1),
        (START + 2, 1),
        (START + 2, 0),
        (START + 3, 3),
        (START + 4, 17),
        (START + 6, 0x40),
        (START + 7, 0x10),
        (START + 8, 0xb0),
        (START + 15, 1),
        (START + SECTOR + 16 + 24, 9),
    ] {
        let mut bad = encoded.clone();
        bad[pos] = value;
        fs::write(&path, bad).unwrap();
        assert!(inspect(&path, "", &p).is_err(), "offset {pos}");
    }
    // 160-entry legacy track table.
    encoded.drain(672..688);
    for pos in (28..672).step_by(4) {
        let n = u32::from_le_bytes(encoded[pos..pos + 4].try_into().unwrap());
        encoded[pos..pos + 4].copy_from_slice(&(n - 16).to_le_bytes());
    }
    fs::write(&path, &encoded).unwrap();
    inspect(&path, "", &p).unwrap();
    encoded.extend_from_within(..);
    fs::write(&path, encoded).unwrap();
    assert!(inspect(&path, "", &p).is_err());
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
