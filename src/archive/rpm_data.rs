//! RPM v4 data packages. No scripts, signatures, links or special files.
//! Always put user content under a private, content-derived /opt directory.
use super::{extended::other, *};
use rpm::{BuildConfig, CompressionWithLevel, FileOptions, Package, PackageBuilder};
use sha2::{Digest, Sha256};
use std::io::{Seek, SeekFrom};

const PREFIX: &str = "spacelibre-data-";
const SUMMARY: &str = "SpaceLibre ZIP data archive";
const MAX_INPUT: u64 = 64 << 20;
const MAX_PACKAGE: u64 = 96 << 20;

pub(super) fn write(
    out: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    level: i64,
    p: &Progress,
) -> Result<()> {
    if entries.len() > 8192
        || entries.iter().map(|e| e.size).sum::<u64>() > MAX_INPUT
        || entries.iter().any(|e| e.name.len() > 1024)
    {
        return Err(Error::Limit);
    }
    let mut content = Vec::with_capacity(entries.len());
    let mut id = Sha256::new();
    for (entry, path) in entries.iter().zip(paths) {
        p.check()?;
        id.update([u8::from(entry.dir)]);
        id.update((entry.name.len() as u32).to_be_bytes());
        id.update(entry.name.as_bytes());
        id.update(entry.size.to_be_bytes());
        let mut data = Vec::with_capacity(entry.size as usize);
        if !entry.dir {
            pack::input(path, entry, p)?.read_to_end(&mut data)?;
            id.update(&data);
        }
        content.push(data);
    }
    let hash = id.finalize();
    let name = format!(
        "{PREFIX}{:032x}",
        u128::from_be_bytes(hash[..16].try_into().unwrap())
    );
    let compression = if level == 0 {
        CompressionWithLevel::None
    } else {
        CompressionWithLevel::Gzip(level as u32)
    };
    let mut builder = PackageBuilder::new(&name, "1", "NOASSERTION", "noarch", SUMMARY);
    builder
        .release("1")
        .using_config(BuildConfig::v4().compression(compression));
    for (entry, data) in entries.iter().zip(content) {
        p.check()?;
        let dest = format!("/opt/{name}/{}", entry.name);
        if entry.dir {
            builder
                .with_dir_entry(FileOptions::dir(dest).permissions(0o755))
                .map_err(other)?;
        } else {
            builder
                .with_file_contents(data, FileOptions::new(dest).permissions(0o644))
                .map_err(other)?;
        }
    }
    p.check()?;
    let package = builder.build().map_err(other)?;
    p.check()?;
    package.write(out).map_err(other)?;
    if out.stream_position()? > MAX_PACKAGE {
        return Err(Error::Limit);
    }
    Ok(())
}

// External packages retain their full relative installation paths. Only
// undo our namespace when both the lead and checked metadata identify it.
pub(super) fn root(file: &mut File, lead: &[u8; 96], p: &Progress) -> Result<Option<String>> {
    let name = lead[10..76].split(|&x| x == 0).next().unwrap_or_default();
    let Some(hex) = name.strip_prefix(PREFIX.as_bytes()) else {
        return Ok(None);
    };
    if hex.len() != 32 || !hex.iter().all(u8::is_ascii_hexdigit) {
        return Ok(None);
    }
    let name = std::str::from_utf8(name).map_err(other)?;
    if file.metadata()?.len() > MAX_PACKAGE {
        return Err(Error::Limit);
    }
    let at = file.stream_position()?;
    p.check()?;
    file.rewind()?;
    let pkg = Package::parse(&mut BufReader::new(&mut *file)).map_err(other)?;
    file.seek(SeekFrom::Start(at))?;
    if pkg.metadata.get_name().map_err(other)? != name
        || pkg.metadata.get_summary().map_err(other)? != SUMMARY
    {
        return Err(Error::Changed);
    }
    let report = pkg.check_digests().map_err(other)?;
    if !report.has_header_digest() || !report.payload_sha256.is_verified() {
        return Err(Error::Changed);
    }
    report.result().map_err(other)?;
    p.check()?;
    Ok(Some(format!("opt/{name}/")))
}
