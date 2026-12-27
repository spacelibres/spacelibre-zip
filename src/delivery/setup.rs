use super::*;
use std::io::{Seek, SeekFrom};
const MAGIC: &[u8; 16] = b"SLZIP-SETUP-0001";
const FOOTER: i64 = 16 + 8 + 64;

fn read_from(mut file: fs::File) -> io::Result<Option<Package>> {
    let len = file.metadata()?.len();
    if len < FOOTER as u64 {
        return Ok(None);
    }
    file.seek(SeekFrom::End(-FOOTER))?;
    let mut sha = [0; 64];
    let mut n = [0; 8];
    let mut magic = [0; 16];
    file.read_exact(&mut sha)?;
    file.read_exact(&mut n)?;
    file.read_exact(&mut magic)?;
    if &magic != MAGIC {
        return Ok(None);
    }
    let size = u64::from_le_bytes(n);
    if size > LIMIT || size > len - FOOTER as u64 {
        return Err(invalid());
    }
    file.seek(SeekFrom::End(-FOOTER - size as i64))?;
    let mut bytes = vec![0; size as usize];
    file.read_exact(&mut bytes)?;
    Package::verified(
        VERSION,
        bytes,
        std::str::from_utf8(&sha).map_err(|_| invalid())?,
    )
    .map(Some)
}
#[cfg(not(test))]
fn embedded(exe: &Path) -> io::Result<Option<Package>> {
    #[cfg(target_os = "macos")]
    if exe.file_name().is_some_and(|s| s == "spacelibre-zip-setup") {
        let path = exe
            .parent()
            .and_then(Path::parent)
            .ok_or_else(invalid)?
            .join("Resources/package.bin");
        return read_from(fs::File::open(path)?)?
            .map(Some)
            .ok_or_else(invalid);
    }
    read_from(fs::File::open(exe)?)
}

// Only the small launcher runs this code. In particular the separate macOS
// resource must contain exactly the binaries pinned at launcher build time.
fn check_binaries(package: &Package, app: &str, server: &str) -> io::Result<()> {
    let mut archive = ZipArchive::new(Cursor::new(&package.bytes))?;
    for (name, expected) in [
        (DESKTOP.to_string(), app),
        (
            DESKTOP.replace("spacelibre-zip", "spacelibre-zip-mcp"),
            server,
        ),
    ] {
        let mut file = archive.by_name(&name)?;
        if file.size() == 0 || file.size() > LIMIT {
            return Err(invalid());
        }
        let mut hash = Sha256::new();
        let mut buf = [0; 32768];
        let mut left = file.size();
        while left > 0 {
            let n = left.min(buf.len() as u64) as usize;
            file.read_exact(&mut buf[..n])?;
            hash.update(&buf[..n]);
            left -= n as u64;
        }
        if hex_digest(hash.finalize().as_slice()) != expected {
            return Err(invalid());
        }
    }
    Ok(())
}
#[cfg(not(test))]
pub(super) fn read() -> io::Result<Option<Package>> {
    let exe = std::env::current_exe()?;
    let package = embedded(&exe)?.ok_or_else(invalid)?;
    check_binaries(
        &package,
        option_env!("SLZIP_APP_SHA").ok_or_else(invalid)?,
        option_env!("SLZIP_MCP_SHA").ok_or_else(invalid)?,
    )?;
    Ok(Some(package))
}
#[test]
fn footer_integrity() {
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(b"starterpayload").unwrap();
    file.write_all(checksum(b"payload").as_bytes()).unwrap();
    file.write_all(&7u64.to_le_bytes()).unwrap();
    file.write_all(MAGIC).unwrap();
    assert_eq!(
        read_from(file.try_clone().unwrap()).unwrap().unwrap().bytes,
        b"payload"
    );
    file.seek(SeekFrom::Start(8)).unwrap();
    file.write_all(b"X").unwrap();
    assert!(read_from(file).is_err());
}
#[test]
#[ignore = "requires a release-tool-generated installer and a reference portable archive"]
fn offline_installer() {
    let path = std::env::var_os("SETUP_PACKAGE").unwrap();
    let package = read_from(fs::File::open(&path).unwrap()).unwrap().unwrap();
    let mut reference = ZipArchive::new(Cursor::new(&package.bytes)).unwrap();
    let mut sha = |name: &str| {
        let mut data = Vec::new();
        reference
            .by_name(name)
            .unwrap()
            .read_to_end(&mut data)
            .unwrap();
        checksum(&data)
    };
    let app = sha(DESKTOP);
    let server = sha(&DESKTOP.replace("spacelibre-zip", "spacelibre-zip-mcp"));
    drop(reference);
    check_binaries(&package, &app, &server).unwrap();
    assert!(check_binaries(&package, &app, "invalid").is_err());
    let d = tempfile::tempdir().unwrap();
    let expected = fs::read(std::env::var_os("SETUP_PORTABLE").unwrap()).unwrap();
    assert_eq!(Sha256::digest(&package.bytes), Sha256::digest(&expected));
    let ready = package.stage(d.path()).unwrap();
    assert!(ready.exe.is_file());
    fs::write(&ready.exe, b"do not overwrite").unwrap();
    assert!(
        Package {
            version: VERSION.into(),
            bytes: expected
        }
        .stage(d.path())
        .is_err()
    );
    assert_eq!(fs::read(ready.exe).unwrap(), b"do not overwrite");
}
