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
