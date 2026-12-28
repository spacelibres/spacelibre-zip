use super::*;
mod dos_jar;
#[test]
fn portable_paths() {
    for name in [
        "..",
        "../hi",
        r"foo\..\bar",
        r"C:\foo",
        "/abc",
        "//abc",
        "a:b",
        "x./a",
        "nul.txt",
        "x/COM3",
        "./",
        "a/./..",
    ] {
        assert!(portable(name).is_err(), "{name}");
    }
    assert_eq!(portable(r".\中文\file").unwrap(), "中文/file");
}
#[test]
fn zip_round_trip_and_selection() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("资料");
    fs::create_dir_all(folder.join("empty")).unwrap();
    fs::write(folder.join("abc"), [1, 2, 3]).unwrap();
    let dest = root.path().join("资料.zip");
    let p = Progress::default();
    create(&[folder], &dest, 6, "秘密", &p).unwrap();
    let cat = inspect(&dest, "", &p).unwrap();
    assert_eq!(cat.size, 3);
    assert!(cat.entries.iter().any(|f| f.encrypted));
    assert!(unpack(&dest, &cat, "wrong", &HashSet::new(), Some(root.path()), &p).is_err());
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
    let out = unpack(
        &dest,
        &cat,
        "秘密",
        &HashSet::from(["资料/abc".into()]),
        Some(root.path()),
        &p,
    )
    .unwrap()
    .unwrap();
    assert!(out.ends_with("资料 (1)"));
    assert_eq!(fs::read(out.join("资料/abc")).unwrap(), [1, 2, 3]);
    assert!(!out.join("资料/empty").exists());
    let out = unpack(
        &dest,
        &cat,
        "秘密",
        &HashSet::from(["资料".into()]),
        Some(root.path()),
        &p,
    )
    .unwrap()
    .unwrap();
    assert!(out.join("资料/empty").is_dir());
    assert!(matches!(create(&[], &dest, 6, "", &p), Err(Error::Exists)));
}

#[test]
fn refuses_bad_zip_and_collisions() {
    for paths in [["good", "../evil"], ["a", "A"], ["C:/etc", "ok"]] {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("bad.zip");
        let mut zip = ZipWriter::new(File::create(&path).unwrap());
        for name in paths {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
        }
        zip.finish().unwrap();
        assert!(inspect(&path, "", &Progress::default()).is_err());
    }
}

#[test]
fn cancellation_and_corrupt_data_leave_no_output() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("a");
    fs::write(&source, "original").unwrap();
    let dest = root.path().join("a.zip");
    let p = Progress::default();
    p.cancel.store(true, Relaxed);
    assert!(matches!(
        create(std::slice::from_ref(&source), &dest, 0, "", &p),
        Err(Error::Cancelled)
    ));
    assert!(!dest.exists());
    p.cancel.store(false, Relaxed);
    create(&[source], &dest, 0, "", &p).unwrap();
    let mut bytes = fs::read(&dest).unwrap();
    let pos = bytes.windows(8).position(|s| s == b"original").unwrap();
    bytes[pos] ^= 1;
    fs::write(&dest, bytes).unwrap();
    let cat = inspect(&dest, "", &p).unwrap();
    assert!(unpack(&dest, &cat, "", &HashSet::new(), Some(root.path()), &p).is_err());
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
}

#[test]
fn reads_seven_tar_tgz() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("data.txt");
    fs::write(&source, "content").unwrap();
    for name in ["data.tar", "data.tar.gz", "data.7z"] {
        let path = root.path().join(name);
        if name.ends_with(".7z") {
            sevenz_rust2::compress_to_path(&source, &path).unwrap();
        } else {
            let mut tar = tar::Builder::new(Vec::new());
            tar.append_path_with_name(&source, "data.txt").unwrap();
            let bytes = tar.into_inner().unwrap();
            if name.ends_with("gz") {
                let mut gz =
                    flate2::write::GzEncoder::new(File::create(&path).unwrap(), Default::default());
                gz.write_all(&bytes).unwrap();
                gz.finish().unwrap();
            } else {
                fs::write(&path, bytes).unwrap()
            }
        }
        let p = Progress::default();
        let cat = inspect(&path, "", &p).unwrap();
        assert_eq!(cat.size, 7);
        unpack(&path, &cat, "", &HashSet::new(), None, &p).unwrap();
        let out = unpack(&path, &cat, "", &HashSet::new(), Some(root.path()), &p)
            .unwrap()
            .unwrap();
        assert_eq!(fs::read_to_string(out.join("data.txt")).unwrap(), "content");
    }
}

#[test]
fn rar_single_volume() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("test.rar");
    let mut builder = rars::Builder::new(rars::ArchiveVersion::Rar50);
    builder
        .add_bytes(
            "资料/hello.txt".as_bytes().to_vec(),
            b"hello".to_vec(),
            None,
            None,
        )
        .unwrap();
    fs::write(&path, builder.to_bytes().unwrap()).unwrap();
    let progress = Progress::default();
    let cat = inspect(&path, "", &progress).unwrap();
    let dest = unpack(
        &path,
        &cat,
        "",
        &HashSet::new(),
        Some(root.path()),
        &progress,
    )
    .unwrap()
    .unwrap();
    assert_eq!(fs::read(dest.join("资料/hello.txt")).unwrap(), b"hello");
}

#[test]
fn all_output_formats_round_trip() {
    round_trip(&[]);
    round_trip(&(0u8..=255).cycle().take(65539).collect::<Vec<_>>());
}
fn round_trip(payload: &[u8]) {
    let root = tempfile::tempdir().unwrap();
    let input = root.path().join("note.bin");
    fs::write(&input, payload).unwrap();
    // T64 requires a PRG load address and a non-empty addressable payload.
    let program = root.path().join("DEMO.prg");
    let prg = [&[1, 8, 0][..], &payload[..payload.len().min(60000)]].concat();
    fs::write(&program, &prg).unwrap();
    let seq = root.path().join("DEMO.seq");
    let resource = root.path().join("note.rsrc");
    fs::write(&resource, payload).unwrap();
    fs::write(&seq, payload).unwrap();
    let atari = root.path().join("ATARI.BIN");
    fs::write(&atari, payload).unwrap();
    let mut failures = vec![];
    let mut count = 0;
    for f in FORMATS.iter().filter(|f| f.writable()) {
        let run = || -> Result<()> {
            // Pack-Ice cannot represent empty output. Use the smallest PRG
            // here and test explicit empty-input rejection in tests/pack_ice.
            let (name, input, payload) =
                if f.kind == Kind::T64 || (f.kind == Kind::PackIce && payload.is_empty()) {
                    ("DEMO.prg", &program, prg.as_slice())
                } else if f.kind == Kind::AppleDouble {
                    ("note.rsrc", &resource, payload)
                } else if matches!(f.kind, Kind::D64 | Kind::Lynx) {
                    ("DEMO.seq", &seq, payload)
                } else if matches!(f.kind, Kind::Atr | Kind::Uc2) {
                    ("ATARI.BIN", &atari, payload)
                } else {
                    ("note.bin", &input, payload)
                };
            let path = root.path().join(format!("{name}.{}", f.suffix));
            assert_eq!(format(&path), Some(*f));
            create(
                std::slice::from_ref(input),
                &path,
                6,
                "",
                &Progress::default(),
            )?;
            let cat = inspect(&path, "", &Progress::default())?;
            assert_eq!(cat.entries.len(), 1, "{f:?}");
            assert_eq!(cat.entries[0].name, name, "{f:?}");
            assert_eq!(cat.size, payload.len() as u64, "{f:?}");
            unpack(&path, &cat, "", &HashSet::new(), None, &Progress::default())?;
            let output = unpack(
                &path,
                &cat,
                "",
                &HashSet::new(),
                Some(root.path()),
                &Progress::default(),
            )?
            .unwrap();
            assert_eq!(fs::read(output.join(name))?, payload, "{f:?}");
            Ok(())
        };
        if let Err(e) = run() {
            failures.push((f.label, e));
        } else {
            count += 1;
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
    assert_eq!(count, 101);
    assert_eq!(FORMATS.len(), 112);
    assert_eq!(
        FORMATS.iter().filter(|f| !f.suffix.contains('.')).count(),
        80
    );
}

fn unarc_fixtures() -> PathBuf {
    let home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".cargo")))
        .unwrap();
    std::env::var_os("UNARC_FIXTURES")
        .map(PathBuf::from)
        .or_else(|| {
            fs::read_dir(home.join("registry/src"))
                .ok()?
                .flatten()
                .map(|d| d.path().join("unarc-rs-0.8.1/tests"))
                .find(|p| p.is_dir())
        })
        .expect(
            "set UNARC_FIXTURES to unarc-rs 0.8.1 tests directory when using a vendored registry",
        )
}

#[test]
fn hyp_invalid_checksum() -> Result<()> {
    let path = unarc_fixtures().join("hyp/invalid.hyp");
    let p = Progress::default();
    let cat = inspect(&path, "", &p)?;
    let parent = tempfile::tempdir()?;
    assert!(
        unpack(
            &path,
            &cat,
            "",
            &Default::default(),
            Some(parent.path()),
            &p
        )
        .is_err()
    );
    assert_eq!(fs::read_dir(parent.path())?.count(), 0);
    Ok(())
}

#[test]
fn sqz_external_store_and_crc() -> Result<()> {
    let fixtures = unarc_fixtures();
    let temp = tempfile::tempdir()?;
    let p = Progress::default();
    for name in ["store.sqz", "wrongcrc.sqz"] {
        let sample = fixtures.join("sqz").join(name);
        // Both upstream stored archives contain a parent traversal. Check
        // rejection first, then isolate payload validation under a safe name.
        assert!(matches!(inspect(&sample, "", &p), Err(Error::Unsafe(_))));
        let mut bytes = fs::read(sample)?;
        assert_eq!(&bytes[28..38], b"..\\LICENSE");
        bytes[28..38].copy_from_slice(b"SAMPLE.TXT");
        bytes[9] = bytes[10..38].iter().copied().fold(0u8, u8::wrapping_add);
        let path = temp.path().join(name);
        fs::write(&path, bytes)?;
        let cat = inspect(&path, "", &p)?;
        let result = unpack(&path, &cat, "", &Default::default(), Some(temp.path()), &p);
        if name == "store.sqz" {
            assert_eq!(
                fs::read(result?.unwrap().join("SAMPLE.TXT"))?,
                fs::read(fixtures.parent().unwrap().join("LICENSE"))?
            );
        } else {
            assert!(result.is_err());
        }
    }
    Ok(())
}

/// The fixtures ship with the pinned dependency. No network or external archiver needed.
#[test]
fn external_archives() {
    let fixtures = unarc_fixtures();
    let files = [
        "ace/license1.ace",
        "ace/license2.ace",
        "amiga/ffs.adf",
        "amiga/ofs.adf",
        "amiga/blocks.hdf",
        "amiga/partitions.hdf",
        "amiga/flat.hdf",
        "arc/store.arc",
        "arc/cpm.arc",
        "arc/crunch.arc",
        "arc/crunch2.arc",
        "arc/squashed.arc",
        "atr/dos20s.atr",
        "atr/dos20d.atr",
        "atr/dos25.atr",
        "d64/test.d64",
        "dms/modes.dms",
        "dms/hd.dms",
        "dms/partial.dms",
        "dms/ndos.dms",
        "fat/pc360.img",
        "ha/asc.ha",
        "ha/copy.ha",
        "ha/hsc.ha",
        "hyp/license.hyp",
        "hyp/stored.hyp",
        "ice/license_lha.ice",
        "jar/license_m1.j",
        "lynx/bare.lnx",
        "lynx/basic.lnx",
        "lzx/license.lzx",
        "lzx/multi.lzx",
        "pi9/MAGGIE.PI9",
        "pi9/KOERPER.PI9",
        "pi9/REBATE.PI9",
        "qqq/license.sq",
        "qqq/license.sq2",
        "sqz/license_m1.sqz",
        "sqz/license_m2.sqz",
        "sqz/license_m3.sqz",
        "sqz/license_m4.sqz",
        "t64/test.t64",
        "t64/c3c6.t64",
        "uc2/normal.uc2",
        "uc2/fast.uc2",
        "uc2/tight.uc2",
        "uc2/stight.uc2",
        "zoo/default.zoo",
        "zoo/store.zoo",
        "zoo/high_per.zoo",
        "arj/method1.arj",
        "arj/method2.arj",
        "arj/method3.arj",
        "arj/method4.arj",
        "cab/license_lzx15.cab",
        "cab/license_mszip.cab",
        "bz2/LICENSE.bz2",
        "gz/LICENSE.gz",
        "xz/LICENSE.xz",
        "Z/LICENSE.Z",
        "zst/LICENSE.zst",
        "tarz/license.tar.Z",
        "tgz/license.tar.gz",
        "txz/license.tar.xz",
        "tbz/license.tar.bz2",
        "tzst/license.tar.zst",
    ];
    let mut failures = vec![];
    for file in files {
        let path = fixtures.join(file);
        let root = tempfile::tempdir().unwrap();
        let run = || -> Result<()> {
            let cat = inspect(&path, "", &Progress::default())?;
            if cat.size == 0 {
                return Err(Error::Changed);
            }
            let dest = unpack(
                &path,
                &cat,
                "",
                &HashSet::new(),
                Some(root.path()),
                &Progress::default(),
            )?
            .unwrap();
            for e in cat.entries.iter().filter(|e| !e.dir) {
                assert_eq!(fs::metadata(dest.join(&e.name))?.len(), e.size);
            }
            if file == "hyp/stored.hyp" {
                assert_eq!(cat.entries.len(), 3);
                assert_eq!(fs::read(dest.join("A"))?, b"a\r\n");
                assert_eq!(fs::read(dest.join("B"))?, b"aaaaaaaaaaaa\r\n");
                assert_eq!(fs::read(dest.join("C"))?, b"aa\r\n");
            }
            if file.starts_with("ace/") {
                assert_eq!(
                    fs::read(dest.join("LICENSE"))?,
                    fs::read(fixtures.join("../LICENSE"))?
                );
            }
            if file.starts_with("dms/") {
                // xDMS 1.3.2, command u. Partial tracks are concatenated
                // in archive order, with no synthetic padding between them.
                use sha2::{Digest, Sha256};
                use std::fmt::Write as _;
                let expected = match file {
                    "dms/modes.dms" => {
                        "db85e8deec00b162ef03e824407136d6fb12ee3142cec82940597084f8c6b866"
                    }
                    "dms/hd.dms" => {
                        "f046d0edb300153f36de8546666edbfc8cb9985043162fb3c7a470fcbc44baaf"
                    }
                    "dms/ndos.dms" => {
                        "3e058128dbe1c259a25c2f0612b6009bf3f0f355d51038fa28f74b42b9f108dd"
                    }
                    "dms/partial.dms" => {
                        "660588e98c568a68ed36c1b70358790d2a105a1272e60cb6f7433b5d1ec0d36a"
                    }
                    _ => unreachable!(),
                };
                let archive = unarc_rs::dms::DmsArchive::open(File::open(&path)?, None).unwrap();
                let mut digest = String::new();
                for byte in Sha256::digest(archive.image()) {
                    write!(digest, "{byte:02x}").unwrap();
                }
                assert_eq!(digest, expected, "{file}");
                if file == "dms/partial.dms" || file == "dms/ndos.dms" {
                    let suffix = if file == "dms/partial.dms" {
                        "tracks"
                    } else {
                        "adf"
                    };
                    assert!(
                        fs::read(dest.join(format!("{}.{suffix}", stem(&path))))?
                            == archive.image()
                    );
                }
            }
            if file.starts_with("pi9/") {
                // Full raw outputs from Ancient 2.3.0. Size alone misses a
                // one-byte shift in backwards references.
                use sha2::{Digest, Sha256};
                let expected = match file {
                    "pi9/KOERPER.PI9" => {
                        "37df27118e66645d3a0abc487a85a7e56ae267c70eac6aebabebc8b1780136ba"
                    }
                    "pi9/MAGGIE.PI9" => {
                        "a0d597384cfaf022604e54dede7b29c943f647e6c94a99f03e9ce0413e327229"
                    }
                    "pi9/REBATE.PI9" => {
                        "ebede1e810058ec577fcef7678ddf90a582854d3e3650399baef9ee0fedcdcef"
                    }
                    _ => unreachable!(),
                };
                let bytes = fs::read(dest.join(stem(&path)))?;
                assert_eq!(bytes.len(), 77824);
                let mut digest = String::new();
                for byte in Sha256::digest(bytes) {
                    use std::fmt::Write as _;
                    write!(digest, "{byte:02x}").unwrap();
                }
                assert_eq!(digest, expected);
            }
            if file == "ice/license_lha.ice" {
                assert_eq!(cat.entries.len(), 1);
                assert_eq!(
                    fs::read(dest.join("license_lha"))?,
                    fs::read(fixtures.parent().unwrap().join("LICENSE"))?
                );
            }
            if file.starts_with("uc2/") || file.starts_with("sqz/") || file == "hyp/license.hyp" {
                assert_eq!(
                    fs::read(dest.join("LICENSE"))?,
                    fs::read(fixtures.parent().unwrap().join("LICENSE"))?
                );
            }
            if file.starts_with("ha/") {
                assert_eq!(
                    fs::read(dest.join("license"))?,
                    fs::read(fixtures.parent().unwrap().join("LICENSE"))?
                );
            }
            if file == "lzx/multi.lzx" {
                assert_eq!(cat.entries.len(), 8);
                assert!(dest.join("docs").is_dir());
                assert_eq!(
                    fs::read(dest.join("docs/LICENSE"))?,
                    fs::read(fixtures.parent().unwrap().join("LICENSE"))?
                );
                let binary = (0u8..=255).cycle().take(40960).collect::<Vec<_>>();
                assert_eq!(fs::read(dest.join("docs/binary.dat"))?, binary);
                assert_eq!(
                    fs::read(dest.join("café.txt"))?,
                    b"Latin-1 name\n".repeat(20)
                );
                assert_eq!(fs::metadata(dest.join("docs/empty"))?.len(), 0);
                let selection = ["docs/binary.dat".to_string()].into();
                let selected = unpack(
                    &path,
                    &cat,
                    "",
                    &selection,
                    Some(root.path()),
                    &Progress::default(),
                )?
                .unwrap();
                assert_eq!(fs::read(selected.join("docs/binary.dat"))?, binary);
                assert!(!selected.join("docs/words.txt").exists());
            }
            if file.starts_with("atr/") {
                let layout = match file {
                    "atr/dos20d.atr" => AtrLayout::Dos20d,
                    "atr/dos25.atr" => AtrLayout::Dos25,
                    _ => AtrLayout::Dos20s,
                };
                let inputs = cat
                    .entries
                    .iter()
                    .map(|e| dest.join(&e.name))
                    .collect::<Vec<_>>();
                let copy = root.path().join("recreated.atr");
                create_atr(&inputs, &copy, layout, None, &Progress::default())?;
                let mut expected = fs::read(&path)?;
                if layout == AtrLayout::Dos20s {
                    // atari-tools deleted GONE.TXT, leaving its slot and data.
                    let slot = 16 + 360 * 128 + 32;
                    assert_eq!(&expected[slot..slot + 5], &[0x80, 1, 0, 96, 0]);
                    assert_eq!(&expected[slot + 5..slot + 16], b"GONE    TXT");
                    let sector = 16 + 95 * 128;
                    assert_eq!(
                        &expected[sector..sector + 108],
                        fs::read(dest.join("FILE_ID.DIZ"))?
                    );
                    expected[sector..sector + 128].fill(0);
                    expected[slot..slot + 16].fill(0);
                }
                assert!(fs::read(copy)? == expected, "{file}");
            }
            if file.starts_with("lynx/") {
                let mut reader = unarc_rs::lynx::LynxArchive::new(File::open(&path)?).unwrap();
                let mut count = 0;
                while let Some(h) = reader.get_next_entry().unwrap() {
                    assert_eq!(reader.read(&h).unwrap(), fs::read(dest.join(h.name))?);
                    count += 1;
                }
                assert_eq!(count, if file.ends_with("bare.lnx") { 6 } else { 5 });
                assert_eq!(cat.entries.len(), count);
            }
            if file.starts_with("d64/") {
                let mut reader = unarc_rs::d64::D64Archive::new(File::open(&path)?).unwrap();
                let mut count = 0;
                while let Some(h) = reader.get_next_entry().unwrap() {
                    assert_eq!(reader.read(&h).unwrap(), fs::read(dest.join(h.name))?);
                    count += 1;
                }
                assert_eq!(count, 10);
                assert_eq!(cat.entries.len(), count);
            }
            if file.starts_with("t64/") {
                let mut reader = unarc_rs::t64::T64Archive::new(File::open(&path)?).unwrap();
                let mut count = 0;
                while let Some(h) = reader.get_next_entry().unwrap() {
                    assert_eq!(reader.read(&h).unwrap(), fs::read(dest.join(h.name))?);
                    count += 1;
                }
                assert_eq!(count, 3);
                assert_eq!(cat.entries.len(), count);
            }
            if file.starts_with("qqq/") {
                let mut reader =
                    unarc_rs::sq::sq_archive::SqArchive::new(File::open(&path)?).unwrap();
                let h = reader.get_next_entry().unwrap().unwrap();
                assert_eq!(reader.read(&h).unwrap(), fs::read(dest.join(h.name))?);
                assert!(reader.get_next_entry().unwrap().is_none());
            }
            if file.starts_with("zoo/") {
                let mut reader =
                    unarc_rs::zoo::zoo_archive::ZooArchive::new(File::open(&path)?).unwrap();
                let h = reader.get_next_entry().unwrap().unwrap();
                assert_eq!(reader.read(&h).unwrap(), fs::read(dest.join(h.name))?);
                assert!(reader.get_next_entry().unwrap().is_none());
            }
            if file.starts_with("arc/") {
                let mut reader =
                    unarc_rs::arc::arc_archive::ArcArchive::new(File::open(&path)?).unwrap();
                let mut seen = 0;
                while let Some(h) = reader.get_next_entry().unwrap() {
                    assert_eq!(reader.read(&h).unwrap(), fs::read(dest.join(h.name))?);
                    seen += 1;
                }
                assert_eq!(seen, cat.entries.len());
            }
            Ok(())
        };
        if let Err(e) = run() {
            failures.push((file, e))
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn nested_and_encrypted_archives() {
    let root = tempfile::tempdir().unwrap();
    let input = root.path().join("资料");
    fs::create_dir(&input).unwrap();
    fs::write(input.join("中文.bin"), [1, 2, 3]).unwrap();
    fs::write(input.join("skip"), [4, 5]).unwrap();
    let latin = root.path().join("files");
    fs::create_dir(&latin).unwrap();
    fs::write(latin.join("file.bin"), [1, 2, 3]).unwrap();
    fs::write(latin.join("skip"), [4, 5]).unwrap();
    let mut failures = vec![];
    for f in FORMATS
        .iter()
        .filter(|f| f.writable() && !f.single() && !f.flat())
    {
        let password = if f.password() { "sample" } else { "" };
        let run = || -> Result<()> {
            let path = root.path().join(format!("test.{}", f.suffix));
            let (input, name) = if matches!(
                f.kind,
                Kind::Arj
                    | Kind::Sit
                    | Kind::Cpt
                    | Kind::Lzx
                    | Kind::Ha
                    | Kind::Adf
                    | Kind::Hdf
                    | Kind::Dms
                    | Kind::Ace
            ) {
                assert!(matches!(
                    create(
                        std::slice::from_ref(&input),
                        &path,
                        1,
                        "",
                        &Progress::default()
                    ),
                    Err(Error::LatinOnly(_)
                        | Error::MacName(_)
                        | Error::HaName(_)
                        | Error::AceName(_))
                ));
                assert!(!path.exists());
                (latin.clone(), "files/file.bin")
            } else {
                (input.clone(), "资料/中文.bin")
            };
            create(
                std::slice::from_ref(&input),
                &path,
                1,
                password,
                &Progress::default(),
            )?;
            let cat = inspect(&path, password, &Progress::default())?;
            if !password.is_empty() {
                assert!(cat.entries.iter().any(|e| e.encrypted), "{f:?}");
                assert!(
                    unpack(
                        &path,
                        &cat,
                        "bad",
                        &HashSet::new(),
                        None,
                        &Progress::default()
                    )
                    .is_err()
                );
            }

            let selection = HashSet::from([name.to_owned()]);
            let out = unpack(
                &path,
                &cat,
                password,
                &selection,
                Some(root.path()),
                &Progress::default(),
            )?
            .unwrap();
            assert_eq!(fs::read(out.join(name))?, [1, 2, 3]);
            assert!(!out.join(input.file_name().unwrap()).join("skip").exists());
            Ok(())
        };
        if let Err(e) = run() {
            failures.push((f.label, e))
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn format_routing_and_refusals() {
    let root = tempfile::tempdir().unwrap();
    let src = root.path().join("a");
    fs::write(&src, "abc").unwrap();
    let paths = std::slice::from_ref(&src);
    let p = Progress::default();
    for ext in extensions() {
        if matches!(ext, "001" | "002") {
            continue;
        }
        assert!(
            supported(&PathBuf::from(format!(
                "sample.{}",
                ext.to_ascii_uppercase()
            ))),
            "{ext}"
        );
    }
    let zip = root.path().join("input.zip");
    create(paths, &zip, 6, "", &p).unwrap();
    for alias in ["jar", "apk", "docx", "unknown"] {
        let dest = zip.with_extension(alias);
        fs::copy(&zip, &dest).unwrap();
        let cat = inspect(&dest, "", &p).unwrap();
        unpack(&dest, &cat, "", &HashSet::new(), None, &p).unwrap();
        assert_eq!(cat.entries[0].name, "a");
    }
    let dest = root.path().join("out.xz");
    assert!(matches!(
        create(&[src.clone(), zip], &dest, 6, "", &p),
        Err(Error::SingleFile)
    ));
    assert!(matches!(
        create(paths, &dest, 6, "secret", &p),
        Err(Error::Unsupported)
    ));
    assert!(!dest.exists());
    assert!(matches!(
        create(paths, &dest.with_extension("abc"), 6, "", &p),
        Err(Error::Unsupported)
    ));
    assert_eq!(stem(Path::new("MY.ARCHIVE.CPIO.XZ")), "MY.ARCHIVE");
    assert_eq!(stem(Path::new("MY.ARCHIVE.TGZ")), "MY.ARCHIVE");
    let encoded = root.path().join("sample.uue");
    fs::write(&encoded, b"begin 644 ../bad\n\x60\nend\n").unwrap();
    assert!(matches!(inspect(&encoded, "", &p), Err(Error::Unsafe(_))));
    fs::write(&encoded, b"begin 644 cat.txt\n#0V%T\n\x60\nend\n").unwrap();
    let cat = inspect(&encoded, "", &p).unwrap();
    let output = unpack(&encoded, &cat, "", &HashSet::new(), Some(root.path()), &p)
        .unwrap()
        .unwrap();
    assert_eq!(fs::read(output.join("cat.txt")).unwrap(), b"Cat");
}

#[test]
fn package_payloads_and_stream_integrity() {
    let root = tempfile::tempdir().unwrap();
    let input = root.path().join("message");
    fs::write(&input, b"payload").unwrap();
    let p = Progress::default();
    let path = root.path().join("data.cpio.gz");
    create(&[input], &path, 6, "", &p).unwrap();
    let mut payload = fs::read(&path).unwrap();
    let mut rpm = vec![0u8; 96];
    rpm[..4].copy_from_slice(b"\xed\xab\xee\xdb");
    for size in [3u8, 5] {
        let mut header = [0u8; 16];
        header[..4].copy_from_slice(b"\x8e\xad\xe8\x01");
        header[15] = size;
        rpm.extend(header);
        rpm.extend(vec![0; if size == 3 { 8 } else { 5 }]);
    }
    rpm.extend_from_slice(&payload);
    let package = root.path().join("test.rpm");
    fs::write(&package, rpm).unwrap();
    let cat = inspect(&package, "", &p).unwrap();
    let dest = unpack(&package, &cat, "", &HashSet::new(), Some(root.path()), &p)
        .unwrap()
        .unwrap();
    assert_eq!(fs::read(dest.join("message")).unwrap(), b"payload");
    payload.pop();
    fs::write(&path, payload).unwrap();
    assert!(inspect(&path, "", &p).is_err());
    let crc = root.path().join("crc.cpio");
    for checksum in [65, 67] {
        let mut w = cpio::newc::Builder::new("data").write_crc(Vec::new(), 1, checksum);
        w.write_all(b"A").unwrap();
        let archive = cpio::newc::trailer(w.finish().unwrap()).unwrap();
        fs::write(&crc, archive).unwrap();
        assert_eq!(inspect(&crc, "", &p).is_ok(), checksum == 65);
    }
}

#[test]
fn xar_metadata_and_content_integrity() {
    let root = tempfile::tempdir().unwrap();
    let a = root.path().join("A & B");
    let b = root.path().join("C");
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();
    fs::write(a.join("file"), "abc").unwrap();
    fs::write(b.join("file"), "def").unwrap();
    let path = root.path().join("sample.xar");
    let p = Progress::default();
    create(&[a, b], &path, 6, "", &p).unwrap();
    let pkg = path.with_extension("pkg");
    fs::copy(&path, &pkg).unwrap();
    let cat = inspect(&pkg, "", &p).unwrap();
    let out = unpack(&pkg, &cat, "", &HashSet::new(), Some(root.path()), &p)
        .unwrap()
        .unwrap();
    assert_eq!(fs::read(out.join("A & B/file")).unwrap(), b"abc");
    assert_eq!(fs::read(out.join("C/file")).unwrap(), b"def");
    let mut data = fs::read(&path).unwrap();
    let heap = 28 + u64::from_be_bytes(data[8..16].try_into().unwrap()) as usize;
    data[heap] ^= 1;
    fs::write(&pkg, &data).unwrap();
    assert!(inspect(&pkg, "", &p).is_err());
    data[heap] ^= 1;
    data[heap + 20] ^= 1;
    fs::write(&pkg, &data).unwrap();
    assert!(unpack(&pkg, &cat, "", &HashSet::new(), Some(root.path()), &p).is_err());
    assert!(!root.path().join("sample (1)").exists());
}

#[test]
fn filesystem_images() {
    let root = tempfile::tempdir().unwrap();
    let base = root.path();
    let folder = base.join("tree");
    fs::create_dir_all(folder.join("first")).unwrap();
    fs::create_dir_all(folder.join("second")).unwrap();
    let data = b"test text data".repeat(18000);
    fs::write(folder.join("one"), &data).unwrap();
    fs::write(folder.join("two"), &data).unwrap();
    for ext in ["wim", "cramfs", "squashfs"] {
        let path = base.join(format!("image.{ext}"));
        let p = Progress::default();
        create(std::slice::from_ref(&folder), &path, 6, "", &p).unwrap();
        assert!(path.metadata().unwrap().len() < data.len() as u64);
        let cat = inspect(&path, "", &p).unwrap();
        let out = unpack(&path, &cat, "", &Default::default(), Some(base), &p)
            .unwrap()
            .unwrap();
        assert!(out.join("tree/first").is_dir() && out.join("tree/second").is_dir());
        for f in ["one", "two"] {
            assert!(fs::read(out.join("tree").join(f)).unwrap() == data);
        }
        let mut bytes = fs::read(&path).unwrap();
        bytes.truncate(63);
        fs::write(&path, bytes).unwrap();
        assert!(inspect(&path, "", &p).is_err());
    }
    let large = base.join("large.bin");
    File::create(&large).unwrap().set_len(1 << 24).unwrap();
    let dest = base.join("large.cramfs");
    assert!(matches!(
        create(&[large], &dest, 6, "", &Progress::default()),
        Err(Error::Limit)
    ));
    assert!(!dest.exists());
}

fn random_bytes(size: usize) -> Vec<u8> {
    let mut x = 372537u32;
    (0..size)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

#[test]
fn volume_roundtrips() {
    for ext in [
        "7z", "rar", "zip", "tar.gz", "wim", "squashfs", "cramfs", "gz",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        let src = base.join("内容");
        let one = ext == "gz";
        let payload = random_bytes(157391);
        if one {
            fs::write(&src, &payload).unwrap();
        } else {
            fs::create_dir_all(src.join("empty")).unwrap();
            fs::write(src.join("data"), &payload).unwrap();
            fs::write(src.join("skip"), [1, 2, 3]).unwrap();
        }
        let path = base.join(format!("backup.{ext}"));
        let pass = if matches!(ext, "7z" | "zip" | "rar") {
            "password"
        } else {
            ""
        };
        let parts = create_volumes(
            std::slice::from_ref(&src),
            &path,
            6,
            pass,
            32768,
            &Progress::default(),
        )
        .unwrap_or_else(|e| panic!("create {ext}: {e:?}"));
        assert!(parts.len() > 3, "{ext} {parts:?}");
        assert!(same_set(&parts));
        for part in &parts {
            assert!(part.metadata().unwrap().len() <= 32768, "{part:?}");
        }
        let cat = inspect(&parts[2], pass, &Progress::default())
            .unwrap_or_else(|e| panic!("inspect {ext}: {e:?}"));
        assert_eq!(cat.volumes, parts.len());
        let target = if one { "backup" } else { "内容/data" };
        let selected = HashSet::from([target.to_owned()]);
        let result = unpack(
            &parts[0],
            &cat,
            pass,
            &selected,
            Some(base),
            &Progress::default(),
        )
        .unwrap_or_else(|e| panic!("extract {ext}: {e:?}"))
        .unwrap();
        assert!(fs::read(result.join(target)).unwrap() == payload);
        assert!(!result.join("内容/skip").exists());
        unpack(
            &parts[0],
            &cat,
            pass,
            &HashSet::new(),
            None,
            &Progress::default(),
        )
        .unwrap();
        if !pass.is_empty() {
            assert!(
                unpack(
                    &parts[0],
                    &cat,
                    "bad",
                    &HashSet::new(),
                    None,
                    &Progress::default()
                )
                .is_err()
            );
        }
        assert!(create_volumes(&[src], &path, 6, pass, 32768, &Progress::default()).is_err());
        let saved = fs::read(&parts[1]).unwrap();
        fs::remove_file(&parts[1]).unwrap();
        assert!(
            matches!(
                inspect(&parts[0], pass, &Progress::default()),
                Err(Error::Volume(2))
            ),
            "{ext}"
        );
        let mut changed = saved.clone();
        changed[2048] ^= 0x10;
        fs::write(&parts[1], changed).unwrap();
        assert!(
            unpack(
                &parts[0],
                &cat,
                pass,
                &HashSet::new(),
                Some(base),
                &Progress::default()
            )
            .is_err(),
            "{ext}"
        );
        fs::write(&parts[1], saved).unwrap();
        let last = parts.last().unwrap();
        let last_data = fs::read(last).unwrap();
        fs::remove_file(last).unwrap();
        assert!(
            inspect(&parts[0], pass, &Progress::default()).is_err(),
            "{ext}"
        );
        fs::write(last, last_data).unwrap();
        if ext != "rar" {
            fs::remove_file(base.join(format!("backup.{ext}.parts.json"))).unwrap();
            let cat = inspect(&parts[0], pass, &Progress::default()).unwrap();
            unpack(
                &parts[0],
                &cat,
                pass,
                &HashSet::new(),
                None,
                &Progress::default(),
            )
            .unwrap();
        }
    }
}

#[test]
fn classic_split_zip() {
    let root = tempfile::tempdir().unwrap();
    let payload = random_bytes(196584);
    let a = root.path().join("one");
    let b = root.path().join("two");
    fs::write(&a, &payload).unwrap();
    fs::write(&b, &payload).unwrap();
    let path = root.path().join("multi.zip");
    let p = Progress::default();
    let parts = create_split_zip(&[a, b], &path, 0, "test", 65536, &p).unwrap();
    assert_eq!(parts[0], path);
    assert!(parts.len() > 5 && same_set(&parts));
    let cat = inspect(&parts[1], "", &p).unwrap();
    assert_eq!(cat.volumes, parts.len());
    assert_eq!(cat.entries.len(), 2);
    let output = unpack(
        &path,
        &cat,
        "test",
        &Default::default(),
        Some(root.path()),
        &p,
    )
    .unwrap()
    .unwrap();
    for file in ["one", "two"] {
        assert!(fs::read(output.join(file)).unwrap() == payload);
    }
    fs::remove_file(path.with_extension("z02")).unwrap();
    assert!(matches!(inspect(&path, "", &p), Err(Error::Volume(2))));
}

#[test]
fn every_writer_can_split() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("SOURCE.prg");
    let mut data = random_bytes(16_385);
    data[..2].copy_from_slice(&[1, 8]);
    fs::write(&input, &data).unwrap();
    for f in FORMATS.iter().filter(|f| f.writable()) {
        let input = if matches!(f.kind, Kind::Atr | Kind::Uc2) {
            let path = dir.path().join("SOURCE.BIN");
            fs::write(&path, &data).unwrap();
            path
        } else if f.kind == Kind::AppleDouble {
            let path = dir.path().join("SOURCE.rsrc");
            fs::write(&path, &data).unwrap();
            path
        } else {
            input.clone()
        };
        let dest = dir.path().join(format!("SOURCE.prg.{}", f.suffix));
        let p = Progress::default();
        let paths = create_volumes(std::slice::from_ref(&input), &dest, 6, "", 8192, &p)
            .unwrap_or_else(|e| panic!("{} {e:?}", f.label));
        assert!(paths.len() >= 2, "{}", f.label);
        let cat = inspect(&paths[0], "", &p).unwrap_or_else(|e| panic!("{} {e:?}", f.label));
        assert_eq!(cat.volumes, paths.len());
        let out = unpack(
            &paths[0],
            &cat,
            "",
            &Default::default(),
            Some(dir.path()),
            &p,
        )
        .unwrap()
        .unwrap();
        assert!(
            fs::read(out.join(input.file_name().unwrap())).unwrap() == data,
            "{}",
            f.label
        );
    }
}

#[test]
fn tiny_or_cancelled_set() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("note");
    fs::write(&src, "tiny").unwrap();
    for ext in ["rar", "7z", "zip"] {
        let dest = dir.path().join(format!("small.{ext}"));
        let p = Progress::default();
        let parts = create_volumes(std::slice::from_ref(&src), &dest, 6, "", 1 << 20, &p).unwrap();
        let cat = inspect(&parts[0], "", &p).unwrap_or_else(|e| panic!("{ext} {e:?}"));
        assert_eq!(cat.size, 4);
        unpack(&parts[0], &cat, "", &Default::default(), None, &p).unwrap();
    }
    let p = Progress::default();
    p.cancel.store(true, Relaxed);
    let dest = dir.path().join("never.7z");
    assert!(matches!(
        create_volumes(&[src], &dest, 6, "", 4096, &p),
        Err(Error::Cancelled)
    ));
    assert!(!dir.path().join("never.7z.001").exists());
}
#[test]
fn native_image_integrity() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path();
    let src = base.join("docs");
    fs::create_dir(&src).unwrap();
    fs::write(src.join("one"), random_bytes(17000)).unwrap();
    fs::write(src.join("two"), b"file data".repeat(60100)).unwrap();
    let p = Progress::default();
    let parts = create_volumes(
        std::slice::from_ref(&src),
        &base.join("image7.swm"),
        6,
        "",
        8192,
        &p,
    )
    .unwrap();
    assert!(parts.len() >= 2 && same_set(&parts));
    assert!(parts[1].ends_with("image72.swm"));
    let mut part = fs::read(&parts[1]).unwrap();
    part[33] ^= 1;
    fs::write(&parts[1], part).unwrap();
    assert!(inspect(&parts[0], "", &p).is_err());
    fs::remove_file(&parts[1]).unwrap();
    assert!(matches!(inspect(&parts[0], "", &p), Err(Error::Volume(2))));
    let esd = base.join("image.esd");
    create(&[src], &esd, 6, "", &p).unwrap();
    let mut b = fs::read(&esd).unwrap();
    assert!(b.len() < 100000);
    b[224..228].fill(255);
    fs::write(&esd, b).unwrap();
    let cat = inspect(&esd, "", &p).unwrap();
    assert!(unpack(&esd, &cat, "", &HashSet::new(), Some(base), &p).is_err());
    assert!(!base.join("image").exists());
}
#[test]
fn zip_workers_preserve_selection_and_cleanup() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let input = base.join("tree");
    fs::create_dir(&input).unwrap();
    let data = random_bytes(350_002);
    for n in 0..8 {
        let bytes = if n % 2 == 0 {
            data.clone()
        } else {
            vec![n; 350_002]
        };
        fs::write(input.join(n.to_string()), bytes).unwrap();
    }
    let p = Progress::default();
    let dest = base.join("threads.zip");
    create(std::slice::from_ref(&input), &dest, 6, "", &p).unwrap();
    {
        let mut reader = ZipArchive::new(File::open(&dest).unwrap()).unwrap();
        for i in 0..8 {
            let entry = reader.by_name(&format!("tree/{i}")).unwrap();
            let expected = if i % 2 == 0 {
                zip::CompressionMethod::Stored
            } else {
                zip::CompressionMethod::Deflated
            };
            assert_eq!(entry.compression(), expected);
            assert_eq!(entry.size(), 350_002);
        }
    }
    let cat = inspect(&dest, "", &p).unwrap();
    let selected = HashSet::from([
        "tree/0".into(),
        "tree/2".into(),
        "tree/4".into(),
        "tree/7".into(),
    ]);
    let out = unpack(&dest, &cat, "", &selected, Some(base), &p)
        .unwrap()
        .unwrap();
    assert!(!out.join("tree/1").exists());
    assert!(fs::read(out.join("tree/0")).unwrap() == data);
    assert!(fs::read(out.join("tree/7")).unwrap() == vec![7; 350_002]);
    let mut bytes = fs::read(&dest).unwrap();
    let pos = bytes.windows(32).position(|s| s == &data[..32]).unwrap();
    bytes[pos] ^= 1;
    fs::write(&dest, bytes).unwrap();
    assert!(unpack(&dest, &cat, "", &Default::default(), Some(base), &p).is_err());
    assert!(!base.join("threads (1)").exists());
}
#[test]
fn block_streams_and_bad_frames() {
    let root = tempfile::tempdir().unwrap();
    let base = root.path();
    let p = Progress::default();
    let input = base.join("data");
    let bytes = b"payload".repeat(170000);
    fs::write(&input, &bytes).unwrap();
    for ext in ["lzo", "lzf", "lzfse", "bz3"] {
        let path = base.join(format!("data.{ext}"));
        create(std::slice::from_ref(&input), &path, 6, "", &p).unwrap();
        let mut encoded = fs::read(&path).unwrap();
        assert!(encoded.len() < bytes.len() / 2);
        let cat = inspect(&path, "", &p).unwrap();
        let out = unpack(&path, &cat, "", &Default::default(), Some(base), &p)
            .unwrap()
            .unwrap();
        assert!(fs::read(out.join("data")).unwrap() == bytes);
        encoded.pop();
        fs::write(&path, &encoded).unwrap();
        assert!(inspect(&path, "", &p).is_err(), "truncated {ext}");
    }
    for (ext, sample) in [
        ("lzf", &b"ZV\x00\x00\x04test"[..]),
        ("lzfse", b"bvx-\x04\0\0\0testbvx$"),
    ] {
        let path = base.join(format!("note.{ext}"));
        fs::write(&path, sample).unwrap();
        let cat = inspect(&path, "", &p).unwrap();
        let dest = unpack(&path, &cat, "", &Default::default(), Some(base), &p)
            .unwrap()
            .unwrap();
        assert_eq!(fs::read(dest.join("note")).unwrap(), b"test");
    }
    let path = base.join("huge.bz3");
    fs::write(&path, b"BZ3v1\xff\xff\xff\x7f").unwrap();
    assert!(matches!(inspect(&path, "", &p), Err(Error::Limit)));
}
#[test]
fn independent_bzip3_streams() {
    let dir = tempfile::tempdir().unwrap();
    let fixtures = std::env::var_os("BZ3_FIXTURES")
        .map(PathBuf::from)
        .or_else(|| {
            let home = std::env::var_os("CARGO_HOME")
                .map(PathBuf::from)
                .or_else(|| dirs::home_dir().map(|h| h.join(".cargo")))?;
            fs::read_dir(home.join("registry/src"))
                .ok()?
                .flatten()
                .map(|d| d.path().join("bzip3-rs-1.2.0/tests/cli/data"))
                .find(|p| p.is_dir())
        })
        .expect("set BZ3_FIXTURES to bzip3-rs 1.2.0 tests/cli/data");
    for name in ["hello.bin", "seq64.bin", "empty.bin", "kilo.bin"] {
        let path = fixtures.join(format!("{name}.bz3"));
        let p = Progress::default();
        let cat = inspect(&path, "", &p).unwrap();
        let out = unpack(&path, &cat, "", &Default::default(), Some(dir.path()), &p)
            .unwrap()
            .unwrap();
        assert_eq!(
            fs::read(out.join(name)).unwrap(),
            fs::read(fixtures.join(name)).unwrap()
        );
    }
}
#[test]
fn published_matrix_matches_build() {
    let rows = include_str!("../../docs/formats.tsv").lines().skip(1);
    assert_eq!(rows.clone().count(), FORMATS.len());
    for (row, format) in rows.zip(FORMATS) {
        let cells = row.split('\t').collect::<Vec<_>>();
        assert_eq!(cells.len(), 8);
        assert_eq!(cells[0], format.label);
        assert_eq!(cells[1], format.suffix);
        assert_eq!(cells[6] == "yes", format.writable());
        assert_eq!(cells[7] != "-", format.writable());
    }
    assert_eq!(
        include_str!("../../CHANGELOG.md")
            .lines()
            .find_map(|line| line.strip_prefix("## ")),
        Some(env!("CARGO_PKG_VERSION"))
    );
}
