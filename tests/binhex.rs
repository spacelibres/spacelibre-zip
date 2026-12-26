use spacelibre_zip::archive::{Progress, create, inspect, unpack};
use std::{fs, io::Read, path::PathBuf};

#[test]
fn binhex_exchange() {
    let base = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs::home_dir().unwrap().join(".cargo"));
    let fixtures = std::env::var_os("BINHEX_FIXTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            fs::read_dir(base.join("registry/src"))
                .unwrap()
                .flatten()
                .map(|item| item.path().join("binhex-rs-0.1.1"))
                .find(|p| p.join("sample.txt.hqx").is_file())
                .unwrap()
        });
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let p = Progress::default();
    for name in ["sample.txt.hqx", "sample-file.hqx"] {
        let path = fixtures.join(name);
        let mut other = binhex::Archive::open(&path).unwrap();
        other.verify().unwrap();
        let mut data = vec![];
        let mut resource = vec![];
        other.data_fork().unwrap().read_to_end(&mut data).unwrap();
        other
            .resource_fork()
            .unwrap()
            .read_to_end(&mut resource)
            .unwrap();
        let cat = inspect(&path, "", &p).unwrap_or_else(|e| panic!("{name} {e:?}"));
        let dir = unpack(&path, &cat, "", &Default::default(), Some(root), &p)
            .unwrap()
            .unwrap();
        assert_eq!(fs::read(dir.join(other.name())).unwrap(), data);
        if !resource.is_empty() {
            assert_eq!(
                fs::read(dir.join(format!("{}.rsrc", other.name()))).unwrap(),
                resource
            )
        }
    }
    let bytes = [vec![0x90; 65538], (0..=255u8).collect(), vec![45; 2048]].concat();
    let src = root.join("demo.txt");
    let output = root.join("written.hqx");
    fs::write(&src, &bytes).unwrap();
    create(&[src], &output, 6, "", &p).unwrap();
    let mut other = binhex::Archive::open(output).unwrap();
    other.verify().unwrap();
    let mut restored = vec![];
    other
        .data_fork()
        .unwrap()
        .read_to_end(&mut restored)
        .unwrap();
    assert!(restored == bytes);
}
