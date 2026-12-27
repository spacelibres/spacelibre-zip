//! Package the exact, already verified Actions ZIP. There is no second build.
//! Signed Mach-O binaries must remain unchanged, so use a bundle on macOS.
use super::{Cursor, Read, ZipArchive, checksum};
use std::io::Write;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const MAGIC: &[u8; 16] = b"SLZIP-SETUP-0001";
const MAC_START: &str = "SpaceLibre ZIP Setup.app/Contents/MacOS/spacelibre-zip-setup";
const MAC_DATA: &str = "SpaceLibre ZIP Setup.app/Contents/Resources/package.bin";
const MAC_INFO: &str = "SpaceLibre ZIP Setup.app/Contents/Info.plist";

pub fn build(platform: &str, v: &str, exe: &str, portable: &[u8]) -> (String, Vec<u8>) {
    let mut desktop = vec![];
    ZipArchive::new(Cursor::new(portable))
        .unwrap()
        .by_name(exe)
        .unwrap()
        .read_to_end(&mut desktop)
        .unwrap();
    let (ext, signature): (&str, &[u8]) = match platform {
        "Windows-X64" => ("exe", b"MZ"),
        "Linux-X64" => ("run", b"\x7fELF"),
        "macOS-Universal" => ("app.zip", b"\xca\xfe\xba\xbe"),
        _ => panic!("unsupported platform"),
    };
    assert!(desktop.starts_with(signature));
    let name = format!("spacelibre-zip-Setup-{platform}-{v}.{ext}");
    let mut payload = portable.to_vec();
    payload.extend_from_slice(checksum(portable).as_bytes());
    payload.extend_from_slice(&(portable.len() as u64).to_le_bytes());
    payload.extend_from_slice(MAGIC);
    if platform == "macOS-Universal" {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let opts = SimpleFileOptions::default()
            .system(zip::System::Unix)
            .compression_method(CompressionMethod::Stored)
            .last_modified_time(zip::DateTime::default());
        zip.start_file(MAC_START, opts.unix_permissions(0o755))
            .unwrap();
        zip.write_all(&desktop).unwrap();
        zip.start_file(MAC_DATA, opts.unix_permissions(0o644))
            .unwrap();
        zip.write_all(&payload).unwrap();
        zip.start_file(MAC_INFO, opts.unix_permissions(0o644))
            .unwrap();
        let plist = include_str!("../../../src/delivery/Info.plist")
            .replace("\r\n", "\n")
            .replace("@VERSION@", v)
            .replace(">spacelibre-zip<", ">spacelibre-zip-setup<")
            .replace(">org.spacelibre.zip<", ">org.spacelibre.zip.setup<")
            .replace(">SpaceLibre ZIP<", ">SpaceLibre ZIP Setup<");
        zip.write_all(plist.as_bytes()).unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        let mut bundle = ZipArchive::new(Cursor::new(&bytes)).unwrap();
        assert_eq!(
            bundle.by_name(MAC_START).unwrap().unix_mode().unwrap() & 0o777,
            0o755
        );
        for (path, expected) in [(MAC_START, &desktop), (MAC_DATA, &payload)] {
            let mut actual = vec![];
            bundle
                .by_name(path)
                .unwrap()
                .read_to_end(&mut actual)
                .unwrap();
            assert_eq!(checksum(&actual), checksum(expected));
        }
        (name, bytes)
    } else {
        desktop.extend_from_slice(&payload);
        (name, desktop)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn setup_preserves_payload_and_is_deterministic() {
        for (platform, header) in [
            ("Windows-X64", b"MZ".as_slice()),
            ("Linux-X64", b"\x7fELF"),
            ("macOS-Universal", b"\xca\xfe\xba\xbe"),
        ] {
            let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
            zip.start_file("app", SimpleFileOptions::default()).unwrap();
            zip.write_all(header).unwrap();
            let portable = zip.finish().unwrap().into_inner();
            let (name, bytes) = build(platform, "0.1.54", "app", &portable);
            assert_eq!(bytes, build(platform, "0.1.54", "app", &portable).1);
            let payload = if name.ends_with(".zip") {
                let mut data = vec![];
                ZipArchive::new(Cursor::new(bytes))
                    .unwrap()
                    .by_name(MAC_DATA)
                    .unwrap()
                    .read_to_end(&mut data)
                    .unwrap();
                data
            } else {
                bytes.strip_prefix(header).unwrap().to_vec()
            };
            assert!(payload.ends_with(MAGIC));
            let n = payload.len() - 88;
            assert_eq!(&payload[..n], &portable);
            assert_eq!(&payload[n..n + 64], checksum(&portable).as_bytes());
            assert_eq!(&payload[n + 64..n + 72], &(n as u64).to_le_bytes());
        }
    }
}
