use sha2::{Digest, Sha256};
use spacelibre_zip::archive::{Error, Progress, create, create_volumes, format, inspect, unpack};
use std::{fs, path::Path, process::Command, sync::atomic::Ordering::Relaxed};

fn run(cmd: &mut Command) -> String {
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{cmd:?} {} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}
fn bsdtar() -> Command {
    Command::new(if cfg!(windows) { "tar.exe" } else { "bsdtar" })
}
fn exchange(reference: bool) {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    let docs = r.join("docs");
    fs::create_dir_all(docs.join("sub")).unwrap();
    fs::create_dir_all(docs.join("empty")).unwrap();
    let data = b"SpaceLibre data package\n".repeat(14000);
    fs::write(docs.join("sub/note"), &data).unwrap();
    fs::write(docs.join("zero"), []).unwrap();
    let p = Progress::default();
    let mut id = String::new();
    for level in [0, 1, 6, 9] {
        let path = r.join(format!("package{level}.rpm"));
        create(std::slice::from_ref(&docs), &path, level, "", &p).unwrap();
        let package = rpm::Package::open(&path).unwrap();
        package.verify_digests().unwrap();
        let m = &package.metadata;
        let name = m.get_name().unwrap();
        assert!(name.starts_with("spacelibre-data-"));
        if level == 0 {
            id = name.to_owned();
        }
        assert_eq!(id, name);
        assert_eq!(m.get_arch().unwrap(), "noarch");
        assert_eq!(m.get_license().unwrap(), "NOASSERTION");
        assert_eq!(m.get_version().unwrap(), "1");
        assert_eq!(m.get_release().unwrap(), "1");
        assert!(m.get_pre_install_script().is_err());
        assert!(m.get_post_install_script().is_err());
        assert_eq!(m.get_file_entries().unwrap().len(), 5);
        let size = fs::metadata(&path).unwrap().len();
        assert_eq!(size < data.len() as u64, level > 0);
        let cat = inspect(&path, "", &p).unwrap();
        assert_eq!(cat.entries.len(), 5);
        let out = unpack(&path, &cat, "", &Default::default(), Some(r), &p)
            .unwrap()
            .unwrap();
        let check = |dir: &Path| {
            assert!(dir.join("docs/empty").is_dir());
            assert!(fs::read(dir.join("docs/zero")).unwrap().is_empty());
            assert!(fs::read(dir.join("docs/sub/note")).unwrap() == data);
        };
        check(&out);
        if reference {
            let dest = r.join(format!("external{level}"));
            fs::create_dir(&dest).unwrap();
            run(bsdtar().arg("-xf").arg(&path).arg("-C").arg(&dest));
            check(&dest.join("opt").join(name));
            #[cfg(target_os = "linux")]
            {
                let info = run(Command::new("rpm")
                    .args(["-qp", "--qf", "%{NAME} %{VERSION}-%{RELEASE} %{ARCH}"])
                    .arg(&path));
                assert_eq!(info.trim(), format!("{name} 1-1 noarch"));
                run(Command::new("rpm").args(["-K", "--nosignature"]).arg(&path));
                let listing = run(Command::new("rpm").arg("-qpl").arg(&path));
                assert!(
                    listing
                        .lines()
                        .any(|l| l == format!("/opt/{name}/docs/sub/note"))
                );
            }
        }
    }
}

#[test]
fn data_package() {
    exchange(false);
}

#[test]
#[ignore = "libarchive bsdtar, also rpm on Linux"]
fn external_extract() {
    exchange(true);
}

#[test]
#[ignore = "set RPM_FIXTURE to rpm upstream hello-2.0-1.x86_64.rpm"]
fn external_read() {
    let file = std::path::PathBuf::from(std::env::var_os("RPM_FIXTURE").unwrap());
    let digest = Sha256::digest(fs::read(&file).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    assert_eq!(
        digest,
        "e05a5191e214b1f05ae2448ebe493e55c6313ab68eaf040b83baa80e25f15d54"
    );
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    let p = Progress::default();
    let cat = inspect(&file, "", &p).unwrap();
    assert_eq!(cat.entries.len(), 5);
    let out = unpack(&file, &cat, "", &Default::default(), Some(r), &p)
        .unwrap()
        .unwrap();
    let other = r.join("reference");
    fs::create_dir(&other).unwrap();
    run(bsdtar().arg("-xf").arg(&file).arg("-C").arg(&other));
    for e in cat.entries.iter().filter(|e| !e.dir) {
        assert!(fs::read(out.join(&e.name)).unwrap() == fs::read(other.join(&e.name)).unwrap());
    }
}

#[test]
fn damage_selection_and_limits() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    let src = r.join("data");
    let path = r.join("test.rpm");
    let p = Progress::default();
    for suffix in ["srpm", "src.rpm", "nosrc.rpm"] {
        let dest = r.join(format!("input.{suffix}"));
        assert!(!format(&dest).unwrap().writable());
    }
    fs::File::create(&src)
        .unwrap()
        .set_len((64 << 20) + 1)
        .unwrap();
    assert!(matches!(
        create(std::slice::from_ref(&src), &path, 6, "", &p),
        Err(Error::Limit)
    ));
    assert!(!path.exists());
    fs::write(&src, b"hello".repeat(3000)).unwrap();
    let extra = r.join("extra");
    fs::write(&extra, b"ignore").unwrap();
    let paths = [src, extra];
    let parts = create_volumes(&paths, &r.join("set.rpm"), 0, "", 4096, &p).unwrap();
    let cat = inspect(&parts[0], "", &p).unwrap();
    let out = unpack(
        &parts[0],
        &cat,
        "",
        &["data".to_owned()].into(),
        Some(r),
        &p,
    )
    .unwrap()
    .unwrap();
    assert!(!out.join("extra").exists());
    assert!(fs::read(out.join("data")).unwrap() == b"hello".repeat(3000));
    fs::remove_file(&parts[1]).unwrap();
    assert!(matches!(inspect(&parts[0], "", &p), Err(Error::Volume(2))));
    create(&paths, &path, 0, "", &p).unwrap();
    let original = fs::read(&path).unwrap();
    let cat = inspect(&path, "", &p).unwrap();
    let check = |bytes: &[u8]| {
        fs::write(&path, bytes).unwrap();
        assert!(inspect(&path, "", &p).is_err());
        assert!(unpack(&path, &cat, "", &Default::default(), Some(r), &p).is_err());
        assert!(!r.join("test").exists());
    };
    check(&original[..original.len() - 1]);
    let data_at = original
        .windows(10)
        .position(|x| x == b"hellohello")
        .unwrap();
    for at in [96, 105, data_at] {
        let mut bytes = original.clone();
        bytes[at] ^= 1;
        check(&bytes);
    }
    let mut bytes = original;
    let at = bytes.windows(5).rposition(|w| w == b"/data").unwrap();
    bytes[at..at + 5].copy_from_slice(b"/../x");
    check(&bytes);
    fs::remove_file(&path).unwrap();
    p.cancel.store(true, Relaxed);
    assert!(create(&paths, &path, 0, "", &p).is_err());
    assert!(!path.exists());
}
