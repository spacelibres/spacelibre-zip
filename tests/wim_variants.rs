use spacelibre_zip::archive::{Progress, create, create_volumes, inspect, unpack};
use std::{fs, path::Path, process::Command};
fn tool(base: &Path, args: &[&str]) {
    let r = Command::new("wimlib-imagex")
        .current_dir(base)
        .args(args)
        .output()
        .unwrap();
    assert!(
        r.status.success(),
        "{args:?} {} {}",
        String::from_utf8_lossy(&r.stdout),
        String::from_utf8_lossy(&r.stderr)
    );
}
#[test]
#[ignore = "requires wimlib-imagex"]
fn variants() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let src = base.join("input");
    fs::create_dir_all(src.join("empty")).unwrap();
    let p = Progress::default();
    let mut seed = 325616u32;
    for name in ["first", "second", "third"] {
        let bytes: Vec<u8> = (0..750_021)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed as u8
            })
            .collect();
        fs::write(src.join(name), bytes).unwrap();
    }
    fs::write(src.join("file.txt"), b"Rust data\n".repeat(110000)).unwrap();
    fs::copy(src.join("first"), src.join("duplicate")).unwrap();
    let check = |path: &Path| {
        for name in ["first", "second", "third", "file.txt", "duplicate"] {
            assert!(
                fs::read(path.join(name)).unwrap() == fs::read(src.join(name)).unwrap(),
                "{name}"
            );
        }
        assert!(path.join("empty").is_dir());
    };
    create(std::slice::from_ref(&src), &base.join("own.esd"), 6, "", &p).unwrap();
    let parts = create_volumes(
        std::slice::from_ref(&src),
        &base.join("own.swm"),
        6,
        "",
        1 << 20,
        &p,
    )
    .unwrap();
    assert!(parts.len() >= 3);
    tool(base, &["verify", "own.esd"]);
    tool(base, &["apply", "own.esd", "1", "unpacked", "--no-acls"]);
    check(&base.join("unpacked/input"));
    tool(base, &["verify", "own.swm", "--ref=own*.swm"]);
    tool(
        base,
        &[
            "apply",
            "own.swm",
            "1",
            "applied",
            "--ref=own*.swm",
            "--no-acls",
        ],
    );
    check(&base.join("applied/input"));
    tool(
        base,
        &[
            "capture",
            "input",
            "foreign.esd",
            "--solid",
            "--solid-chunk-size=1M",
            "--no-acls",
        ],
    );
    tool(
        base,
        &[
            "capture",
            "input",
            "foreign.wim",
            "--compress=LZX",
            "--no-acls",
        ],
    );
    tool(base, &["split", "foreign.wim", "foreign.swm", "1"]);
    for name in ["foreign.esd", "foreign2.swm", "own.esd", "own3.swm"] {
        let path = base.join(name);
        let cat = inspect(&path, "", &p).unwrap_or_else(|e| panic!("{name} {e:?}"));
        let out = unpack(&path, &cat, "", &Default::default(), Some(base), &p)
            .unwrap_or_else(|e| panic!("{name} {e:?}"))
            .unwrap();
        if name.starts_with("own") {
            check(&out.join("input"));
        } else {
            check(&out);
        }
    }
}
