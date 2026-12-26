//! External programs are independent test oracles in the Linux CI job.
//! No production code invokes them.
#![cfg(target_os = "linux")]
use spacelibre_zip::archive::{Progress, create, inspect, unpack};
use std::{fs, path::Path, process::Command};

fn run(cmd: &mut Command) {
    let out = cmd.output().unwrap_or_else(|e| panic!("{cmd:?}: {e}"));
    assert!(
        out.status.success(),
        "{cmd:?}\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
#[ignore = "requires unar"]
fn amiga_lzx_stored_and_compressed() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let dir = root.join("docs");
    fs::create_dir(&dir).unwrap();
    let bytes = b"SpaceLibre ZIP Amiga LZX test\n".repeat(40000);
    fs::write(dir.join("first.txt"), &bytes).unwrap();
    fs::write(dir.join("small.txt"), b"small").unwrap();
    fs::write(dir.join("empty"), []).unwrap();
    fs::write(dir.join("trailing"), []).unwrap();
    for level in [0, 1, 6, 9] {
        let path = root.join(format!("archive{level}.lzx"));
        create(
            std::slice::from_ref(&dir),
            &path,
            level,
            "",
            &Progress::default(),
        )
        .unwrap();
        let out = root.join(format!("read{level}"));
        fs::create_dir(&out).unwrap();
        run(Command::new("unar").args(["-D", "-o"]).arg(&out).arg(&path));
        assert!(fs::read(out.join("docs/first.txt")).unwrap() == bytes);
        assert_eq!(fs::read(out.join("docs/small.txt")).unwrap(), b"small");
        assert_eq!(fs::metadata(out.join("docs/empty")).unwrap().len(), 0);
        assert_eq!(fs::metadata(out.join("docs/trailing")).unwrap().len(), 0);
    }
}

#[test]
#[ignore = "requires mtools and unar"]
fn classic_formats() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let input = root.join("demo.txt");
    let data = b"abcab a".repeat(4096);
    fs::write(&input, &data).unwrap();
    let p = Progress::default();
    let img = root.join("test.img");
    create(std::slice::from_ref(&input), &img, 6, "", &p).unwrap();
    let copy = root.join("copied.txt");
    run(Command::new("mcopy")
        .arg("-i")
        .arg(&img)
        .arg("::demo.txt")
        .arg(&copy));
    assert!(fs::read(copy).unwrap() == data);
    let sit = root.join("test.sit");
    create(&[input], &sit, 6, "", &p).unwrap();
    let extracted = root.join("outside");
    fs::create_dir(&extracted).unwrap();
    run(Command::new("unar")
        .args(["-D", "-o"])
        .arg(&extracted)
        .arg(sit));
    assert!(fs::read(extracted.join("demo.txt")).unwrap() == data);
    let runs = root.join("runs.dat");
    let data = [vec![0x90; 1000], vec![b'Z'; 1000], vec![0; 1000]].concat();
    fs::write(&runs, &data).unwrap();
    let sit = root.join("runs.sit");
    create(&[runs], &sit, 6, "", &p).unwrap();
    assert_eq!(fs::read(&sit).unwrap()[23], 1);
    run(Command::new("unar")
        .args(["-D", "-o"])
        .arg(&extracted)
        .arg(sit));
    assert!(fs::read(extracted.join("runs.dat")).unwrap() == data);
}

#[test]
#[ignore = "requires unar"]
fn arc_methods() {
    let runs: Vec<_> = (0..=255u8)
        .flat_map(|b| std::iter::repeat_n(b, 12))
        .collect();
    for (level, method, data) in [
        (0, 2, b"123456789".to_vec()),
        (1, 3, runs.clone()),
        (6, 4, b"ABAC".repeat(20000)),
        (9, 8, runs.repeat(1500)),
        (9, 9, (0..=255u8).collect::<Vec<_>>().repeat(1900)),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let input = tmp.path().join("demo.bin");
        let arc = tmp.path().join("sample.arc");
        let output = tmp.path().join("outside");
        fs::create_dir(&output).unwrap();
        fs::write(&input, &data).unwrap();
        create(&[input], &arc, level, "", &Progress::default()).unwrap();
        assert_eq!(fs::read(&arc).unwrap()[1], method);
        run(Command::new("unar")
            .args(["-D", "-o"])
            .arg(&output)
            .arg(&arc));
        assert!(
            fs::read(output.join("demo.bin")).unwrap() == data,
            "method {method}"
        );
    }
}

#[test]
#[ignore = "requires unar"]
fn zoo_methods() {
    let data = (0..=255u8).collect::<Vec<_>>().repeat(512);
    for (level, method) in [(0, 0), (1, 1), (6, 2)] {
        let tmp = tempfile::tempdir().unwrap();
        let input = tmp.path().join("demo.bin");
        let archive = tmp.path().join("sample.zoo");
        let output = tmp.path().join("outside");
        fs::create_dir(&output).unwrap();
        fs::write(&input, &data).unwrap();
        create(&[input], &archive, level, "", &Progress::default()).unwrap();
        assert_eq!(fs::read(&archive).unwrap()[47], method);
        run(Command::new("unar")
            .args(["-D", "-o"])
            .arg(&output)
            .arg(&archive));
        assert!(
            fs::read(output.join("demo.bin")).unwrap() == data,
            "method {method}"
        );
    }
}

#[test]
#[ignore = "requires unar"]
fn standalone_squeeze() {
    let tmp = tempfile::tempdir().unwrap();
    let data = [b"SQ stream".repeat(10000), vec![0x90; 35], vec![1; 256]].concat();
    let input = tmp.path().join("demo.bin");
    let path = tmp.path().join("archive.sq");
    let output = tmp.path().join("out");
    fs::create_dir(&output).unwrap();
    fs::write(&input, &data).unwrap();
    create(&[input], &path, 6, "", &Progress::default()).unwrap();
    run(Command::new("unar")
        .args(["-D", "-o"])
        .arg(&output)
        .arg(&path));
    assert!(fs::read(output.join("demo.bin")).unwrap() == data);
}

#[test]
#[ignore = "requires cbmconvert"]
fn t64_programs() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("DEMO.prg");
    let archive = t.path().join("demo.t64");
    let dest = t.path().join("out");
    fs::create_dir(&dest).unwrap();
    let raw = [&[1, 8][..], &b"retro".repeat(600)].concat();
    fs::write(&src, &raw).unwrap();
    create(&[src], &archive, 6, "", &Progress::default()).unwrap();
    run(Command::new("cbmconvert")
        .current_dir(&dest)
        .args(["-N", "-t"])
        .arg(&archive));
    let extracted: Vec<_> = fs::read_dir(&dest)
        .unwrap()
        .map(|e| fs::read(e.unwrap().path()).unwrap())
        .collect();
    assert_eq!(extracted, vec![raw]);
}

#[test]
#[ignore = "requires cbmconvert"]
fn d64_exchange() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let src = root.join("DEMO.prg");
    let archive = root.join("demo.d64");
    let dest = root.join("out");
    fs::create_dir(&dest).unwrap();
    let raw = [&[1, 8][..], &b"retro".repeat(600)].concat();
    fs::write(&src, &raw).unwrap();
    let p = Progress::default();
    create(&[src], &archive, 6, "", &p).unwrap();
    run(Command::new("cbmconvert")
        .current_dir(&dest)
        .args(["-N", "-d"])
        .arg(&archive));
    let extracted: Vec<_> = fs::read_dir(&dest)
        .unwrap()
        .map(|e| fs::read(e.unwrap().path()).unwrap())
        .collect();
    assert_eq!(extracted.len(), 1);
    assert!(extracted[0] == raw);
    fs::write(root.join("foreign.prg"), &raw).unwrap();
    run(Command::new("cbmconvert").current_dir(root).args([
        "-n",
        "-D4",
        "foreign.d64",
        "foreign.prg",
    ]));
    let foreign = root.join("foreign.d64");
    let cat = inspect(&foreign, "", &p).unwrap();
    assert_eq!(cat.entries.len(), 1);
    let dir = unpack(&foreign, &cat, "", &Default::default(), Some(root), &p)
        .unwrap()
        .unwrap();
    assert!(fs::read(dir.join(&cat.entries[0].name)).unwrap() == raw);
}

fn check_files(path: &Path, data: &[u8]) {
    assert!(fs::read(path.join("text.txt")).unwrap() == data);
    assert!(fs::read(path.join("copy.bin")).unwrap() == data);
    assert_eq!(fs::read(path.join("中文.txt")).unwrap(), b"demo");
    assert!(path.join("empty").is_dir());
}

fn images(ext: &str) {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path();
    let src = base.join("docs");
    fs::create_dir_all(src.join("empty")).unwrap();
    let data = b"spacelibre ZIP / Rust\n".repeat(13000);
    fs::write(src.join("text.txt"), &data).unwrap();
    fs::write(src.join("copy.bin"), &data).unwrap();
    fs::write(src.join("中文.txt"), "demo").unwrap();
    let ours = base.join(format!("ours.{ext}"));
    create(
        std::slice::from_ref(&src),
        &ours,
        6,
        "",
        &Progress::default(),
    )
    .unwrap();
    assert!(fs::metadata(&ours).unwrap().len() < data.len() as u64);
    let extracted = base.join("outside");
    let foreign = base.join(format!("other.{ext}"));
    match ext {
        "wim" => {
            run(Command::new("wimlib-imagex").arg("verify").arg(&ours));
            run(Command::new("wimlib-imagex")
                .arg("apply")
                .arg(&ours)
                .arg("1")
                .arg(&extracted));
            run(Command::new("wimlib-imagex")
                .arg("capture")
                .arg(&src)
                .arg(&foreign)
                .arg("--compress=LZX"));
        }
        "squashfs" => {
            run(Command::new("unsquashfs")
                .arg("-d")
                .arg(&extracted)
                .arg(&ours));
            run(Command::new("mksquashfs").arg(&src).arg(&foreign).args([
                "-noappend",
                "-comp",
                "xz",
            ]));
        }
        "cramfs" => {
            run(Command::new("fsck.cramfs")
                .arg(format!("--extract={}", extracted.display()))
                .arg(&ours));
            run(Command::new("mkfs.cramfs").arg(&src).arg(&foreign));
        }
        _ => unreachable!(),
    }
    check_files(&extracted.join("docs"), &data);
    let catalog = inspect(&foreign, "", &Progress::default()).unwrap();
    let dest = unpack(
        &foreign,
        &catalog,
        "",
        &Default::default(),
        Some(base),
        &Progress::default(),
    )
    .unwrap()
    .unwrap();
    check_files(&dest, &data);
}

#[test]
#[ignore = "requires wimtools"]
fn wim() {
    images("wim");
}
#[test]
#[ignore = "requires squashfs-tools"]
fn squashfs() {
    images("squashfs");
}
#[test]
#[ignore = "requires util-linux"]
fn cramfs() {
    images("cramfs");
}

#[test]
#[ignore = "requires 7-Zip and Info-ZIP"]
fn volumes() {
    use spacelibre_zip::archive::{create_split_zip, create_volumes};
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path();
    let data = b"volume data".repeat(30000);
    let src = base.join("sample.txt");
    fs::write(&src, &data).unwrap();
    let seven = if Command::new("7zz").arg("i").output().is_ok() {
        "7zz"
    } else {
        "7z"
    };
    let p = Progress::default();
    for ext in ["zip", "7z"] {
        let writer = if ext == "zip" {
            create_split_zip
        } else {
            create_volumes
        };
        let output = base.join(format!("ours.{ext}"));
        let files = writer(std::slice::from_ref(&src), &output, 0, "", 65536, &p).unwrap();
        assert!(files.len() >= 5);
        let verify = Command::new(seven)
            .arg("x")
            .arg("-so")
            .arg(&files[0])
            .output()
            .unwrap();
        assert!(
            verify.status.success() && verify.stdout == data,
            "{ext} {}",
            String::from_utf8_lossy(&verify.stderr)
        );
    }
    run(Command::new(seven).current_dir(base).args([
        "a",
        "-mx=0",
        "-v64k",
        "foreign.7z",
        "sample.txt",
    ]));
    run(Command::new("zip").current_dir(base).args([
        "-0",
        "-s",
        "64k",
        "foreign.zip",
        "sample.txt",
    ]));
    for path in ["foreign.7z.001", "foreign.z01", "foreign.zip"] {
        let path = base.join(path);
        let cat = inspect(&path, "", &p).unwrap();
        let output = unpack(&path, &cat, "", &Default::default(), Some(base), &p)
            .unwrap()
            .unwrap();
        assert!(fs::read(output.join("sample.txt")).unwrap() == data);
    }
}
#[test]
#[ignore = "requires lzop"]
fn lzop() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path();
    let input = base.join("payload");
    let bytes = b"Interoperable LZO1X data".repeat(30000);
    fs::write(&input, &bytes).unwrap();
    let ours = base.join("ours.lzo");
    let foreign = base.join("external.lzo");
    let p = Progress::default();
    create(std::slice::from_ref(&input), &ours, 6, "", &p).unwrap();
    let result = Command::new("lzop").arg("-dc").arg(&ours).output().unwrap();
    assert!(result.status.success() && result.stdout == bytes);
    run(Command::new("lzop").arg("-o").arg(&foreign).arg(&input));
    let cat = inspect(&foreign, "", &p).unwrap();
    let out = unpack(&foreign, &cat, "", &Default::default(), Some(base), &p)
        .unwrap()
        .unwrap();
    assert!(fs::read(out.join("external")).unwrap() == bytes);
}
