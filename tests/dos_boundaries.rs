use spacelibre_zip::archive::{Progress, create, inspect, unpack};
use std::{fs, process::Command};
use unarc_rs::sqz::sqz_archive::SqzArchive;
// Alternate incompressible regions with repeatable patterns around LZ,
// token-count and window boundaries. Independent readers must recover
// all 116 files, including four empty files.
#[test]
fn sqz_sizes() {
    check_sizes("sqz");
}

#[test]
fn hyp_sizes() {
    check_sizes("hyp");
}

#[test]
#[ignore = "klauspost/uc2 1.0.0"]
fn uc2_sizes() {
    check_sizes("uc2");
}

fn check_sizes(suffix: &str) {
    let mut seed = 1234u32;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut sources = Vec::new();
    let sizes = [
        0, 1, 3, 7, 13, 63, 64, 65, 127, 128, 129, 130, 131, 255, 256, 1024, 4096, 8192, 16383,
        16384, 16385, 32760, 32767, 32768, 32769, 65535, 65536, 65537, 262143,
    ];
    for n in sizes {
        for mode in 0..4 {
            let mut v = Vec::new();
            for i in 0..n {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                v.push(match mode {
                    0 => 0,
                    1 => seed as u8,
                    2 => (i % 251) as u8,
                    _ => {
                        if i % 4000 < 2000 {
                            65
                        } else {
                            (seed & 7) as u8
                        }
                    }
                });
            }
            let path = root.join(format!("S{:04}.BIN", sources.len()));
            fs::write(&path, v).unwrap();
            sources.push(path);
        }
    }

    let name = format!("check.{suffix}");
    let output = root.join(&name);
    let p = Progress::default();
    create(&sources, &output, 6, "", &p).unwrap();
    let cat = inspect(&output, "", &p).unwrap();
    assert_eq!(cat.entries.len(), sources.len());
    let target = unpack(&output, &cat, "", &Default::default(), Some(root), &p)
        .unwrap()
        .unwrap();
    for f in &sources {
        assert!(fs::read(f).unwrap() == fs::read(target.join(f.file_name().unwrap())).unwrap());
    }
    if suffix == "sqz" {
        let mut reader = SqzArchive::new(fs::File::open(&output).unwrap()).unwrap();
        let mut count = 0;
        let mut compressed = 0;
        while let Some(e) = reader.get_next_entry().unwrap() {
            assert!(reader.read(&e).unwrap() == fs::read(root.join(&e.name)).unwrap());
            count += 1;
            if e.method == 1 {
                compressed += 1;
            }
        }
        assert_eq!(count, sources.len());
        assert!(compressed > 0 && compressed < count);
    } else if suffix == "hyp" {
        use unarc_rs::hyp::{header::CompressionMethod, hyp_archive::HypArchive};
        let mut reader = HypArchive::new(fs::File::open(&output).unwrap()).unwrap();
        let mut names = std::collections::HashSet::new();
        let mut hp = 0;
        while let Some(e) = reader.get_next_entry().unwrap() {
            assert!(names.insert(e.name.clone()));
            assert!(reader.read(&e).unwrap() == fs::read(root.join(&e.name)).unwrap());
            if e.compression_method == CompressionMethod::Compressed {
                hp += 1;
            }
        }
        assert_eq!(names.len(), sources.len());
        assert!(hp > 0 && hp < names.len());
    } else {
        let ext = tempfile::tempdir().unwrap();
        fs::copy(&output, ext.path().join(&name)).unwrap();
        let result = Command::new(
            std::env::var_os("UC2_REFERENCE")
                .expect("set UC2_REFERENCE to absolute uc2 executable"),
        )
        .current_dir(ext.path())
        .args(["e", &name])
        .output()
        .unwrap();
        assert!(
            result.status.success(),
            "{} {}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        for f in &sources {
            assert!(
                fs::read(f).unwrap() == fs::read(ext.path().join(f.file_name().unwrap())).unwrap()
            );
        }
    }
    println!(
        "{} entries={} raw={} archive={} native and independent extraction verified",
        suffix,
        sources.len(),
        cat.size,
        output.metadata().unwrap().len()
    );
}
