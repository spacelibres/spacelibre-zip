use spacelibre_zip::archive::{self, Progress};
use std::{fs, io::Read};
#[test]
fn gzip_stream_and_containers() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("notes");
    for bytes in [Vec::new(), b"abc:123\n".repeat(32800)] {
        fs::write(&input, &bytes).unwrap();
        for suffix in ["gz", "tar.gz", "cpio.gz"] {
            let p = Progress::default();
            let path = dir.path().join(format!("notes.{suffix}"));
            archive::create(std::slice::from_ref(&input), &path, 9, "", &p).unwrap();
            let data = fs::read(&path).unwrap();
            assert_eq!(&data[..4], &[31, 139, 8, 0]);
            let mut decoded = Vec::new();
            flate2::read::GzDecoder::new(&data[..])
                .read_to_end(&mut decoded)
                .unwrap();
            if suffix == "gz" {
                assert_eq!(decoded, bytes)
            }
            let catalog = archive::inspect(&path, "", &p).unwrap();
            let root = archive::unpack(
                &path,
                &catalog,
                "",
                &Default::default(),
                Some(dir.path()),
                &p,
            )
            .unwrap()
            .unwrap();
            assert_eq!(fs::read(root.join("notes")).unwrap(), bytes);
            fs::remove_file(path).unwrap();
        }
    }
}
