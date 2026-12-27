use spacelibre_zip::archive::Error;
use std::path::{Path, PathBuf};

pub fn nautilus() -> bool {
    cfg!(target_os = "linux")
        && std::env::var_os("NAUTILUS_SCRIPT_SELECTED_FILE_PATHS").is_some()
        && std::env::args_os()
            .next()
            .is_some_and(|p| Path::new(&p).ends_with("nautilus/scripts/SpaceLibre ZIP"))
}

pub fn quick_destination(paths: &[PathBuf]) -> Result<PathBuf, Error> {
    let first = paths.first().ok_or(Error::Changed)?;
    let parent = first.parent().ok_or(Error::Changed)?;
    if paths
        .iter()
        .any(|p| !p.exists() || p.parent() != Some(parent) || p.file_name().is_none())
    {
        return Err(Error::Changed);
    }
    let stem = if paths.len() > 1 {
        parent
            .file_name()
            .unwrap_or_else(|| std::ffi::OsStr::new("Archive"))
    } else if first.is_dir() {
        first.file_name().unwrap()
    } else {
        first.file_stem().ok_or(Error::Changed)?
    };
    for n in 1..=9999 {
        let mut name = stem.to_os_string();
        if n > 1 {
            name.push(format!(" ({n})"));
        }
        name.push(".zip");
        let path = parent.join(name);
        match path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(path),
            Err(e) => return Err(e.into()),
            Ok(_) => {}
        }
    }
    Err(Error::Exists)
}
#[test]
fn quick_preserves_existing_and_handles_directories() {
    use spacelibre_zip::archive::{self, Progress};
    use std::fs;
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("资料 & v.2");
    fs::create_dir(&src).unwrap();
    let input = src.join("test 1.txt");
    fs::write(&input, b"abc").unwrap();
    let prior = src.join("test 1.zip");
    fs::write(&prior, b"keep").unwrap();
    let p = Progress::default();
    for (path, out) in [
        (&input, src.join("test 1 (2).zip")),
        (&src, tmp.path().join("资料 & v.2.zip")),
    ] {
        let group = std::slice::from_ref(path);
        let dest = quick_destination(group).unwrap();
        assert_eq!(out, dest);
        archive::create(group, &dest, 6, "", &p).unwrap();
        let cat = archive::inspect(&dest, "", &p).unwrap();
        archive::unpack(&dest, &cat, "", &Default::default(), None, &p).unwrap();
    }
    assert_eq!(fs::read(prior).unwrap(), b"keep");
    assert!(quick_destination(&[input, src]).is_err());
}
