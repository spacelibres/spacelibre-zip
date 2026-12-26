use spacelibre_zip::archive::{Progress, create, inspect, unpack};
use std::{fs, path::Path, process::Command};

#[test]
#[ignore = "needs the upstream pna CLI on PATH"]
fn pna_exchange() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let dir = root.join("资料");
    fs::create_dir_all(dir.join("empty")).unwrap();
    let mut data = vec![0; 180_000];
    getrandom::fill(&mut data).unwrap();
    data.extend(vec![15; 150_000]);
    fs::write(dir.join("a.bin"), &data).unwrap();
    fs::write(dir.join("empty.bin"), []).unwrap();
    fs::write(dir.join("末尾.txt"), b"hello").unwrap();
    let check = |out: &Path| {
        let d = out.join("资料");
        assert!(d.join("empty").is_dir());
        assert!(fs::read(d.join("a.bin")).unwrap() == data);
        assert_eq!(fs::read(d.join("empty.bin")).unwrap(), b"");
        assert_eq!(fs::read(d.join("末尾.txt")).unwrap(), b"hello");
    };
    let run = |args: &[&str]| {
        let out = Command::new("pna")
            .current_dir(root)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?} {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    let p = Progress::default();
    create(&[dir], &root.join("ours.pna"), 6, "", &p).unwrap();
    run(&["extract", "--file", "ours.pna", "--out-dir", "restored"]);
    check(&root.join("restored"));
    for method in ["--store", "--deflate", "--xz", "--zstd"] {
        let name = format!("test{method}.pna");
        run(&[
            "create",
            method,
            "--file",
            &name,
            "--preserve-timestamps",
            "-r",
            "资料",
        ]);
        let input = root.join(&name);
        let catalog = inspect(&input, "", &p).unwrap_or_else(|e| panic!("{name} {e:?}"));
        assert_eq!(catalog.size, data.len() as u64 + 5);
        let out = unpack(&input, &catalog, "", &Default::default(), Some(root), &p)
            .unwrap_or_else(|e| panic!("{name} {e:?}"))
            .unwrap();
        check(&out);
    }
    run(&["create", "--solid", "--file", "solid.pna", "-r", "资料"]);
    assert!(inspect(&root.join("solid.pna"), "", &p).is_err());
}
