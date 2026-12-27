//! Collect original Cargo source packages for the archive engines actually used.
//! Reads the local registry cache only, never downloads or executes survey results.
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::Write,
    path::PathBuf,
    process::Command,
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const ENGINES: &str = "amiga-lzx ar atlas-cramfs atlas-fs-core atlas-wim brotli brotli-decompressor bzip2 bzip3-rs cab compcol cpio deflate64 delharc disk-core fatfs flate2 fs-squashfs libbz2-rs-sys libmkiso libzstd-bitexact-rs lz4_flex lzf-rust lzfse_rust lzma-rs lzma-rust2 lzxd miniz_oxide ms-compress oxiarc-core oxiarc-lzhuf ppmd-rust rars rpm rust-lzo1x ruzstd salzweg sevenz-rust2 snap stuffit stuffr stuffr-core stuffr-formats tar unarc-rs zip zlib-rs";
fn main() {
    let result = Command::new("cargo")
        .args([
            "tree",
            "--locked",
            "--offline",
            "--prefix",
            "none",
            "--format",
            "{p}|{r}|{l}",
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let home = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|d| d.join(".cargo")))
        .unwrap();
    let cache: Vec<_> = fs::read_dir(home.join("registry/cache"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    let tree = String::from_utf8(result.stdout).unwrap();
    let lock = fs::read_to_string("Cargo.lock")
        .unwrap()
        .replace("\r\n", "\n");
    let mut packs = BTreeMap::new();
    let mut wanted = ENGINES.split_whitespace().collect::<BTreeSet<_>>();
    for line in tree.lines() {
        let mut parts = line.trim_end_matches(" (*)").split('|');
        let Some((name, version)) = parts.next().unwrap().split_once(" v") else {
            continue;
        };
        if !ENGINES.split_whitespace().any(|s| s == name) {
            continue;
        }
        wanted.remove(name);
        packs.insert(
            (name, version),
            (parts.next().unwrap(), parts.next().unwrap()),
        );
    }
    assert!(
        wanted.is_empty(),
        "update the reviewed engine list {wanted:?}"
    );
    let mut index = String::from("crate\tversion\trepository\tlicense\tsha256\n");
    let mut tmp = tempfile::NamedTempFile::new_in("target").unwrap();
    let mut dest = ZipWriter::new(tmp.as_file_mut());
    let opt = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (&(name, version), &(url, license)) in &packs {
        let filename = format!("{name}-{version}.crate");
        let data = cache
            .iter()
            .find_map(|dir| fs::read(dir.join(&filename)).ok())
            .unwrap_or_else(|| panic!("missing {filename}"));
        let mut hash = String::with_capacity(64);
        for byte in Sha256::digest(&data) {
            use std::fmt::Write as _;
            write!(hash, "{byte:02x}").unwrap();
        }
        let key = format!("name = \"{name}\"\nversion = \"{version}\"");
        assert!(
            lock.split("[[package]]").any(
                |p| p.trim().starts_with(&key) && p.contains(&format!("checksum = \"{hash}\""))
            ),
            "checksum mismatch for {filename}"
        );
        index.push_str(&format!("{name}\t{version}\t{url}\t{license}\t{hash}\n"));
        dest.start_file(filename, opt).unwrap();
        dest.write_all(&data).unwrap();
    }
    dest.start_file("codec-sources.tsv", opt).unwrap();
    dest.write_all(index.as_bytes()).unwrap();
    dest.finish().unwrap();
    let path = format!(
        "target/spacelibre-zip-codecs-{}.zip",
        env!("CARGO_PKG_VERSION")
    );
    tmp.persist(&path).unwrap();
    fs::write("docs/codec-sources.tsv", index).unwrap();
    println!(
        "{} source packages, {} crates in {path}",
        packs.len(),
        ENGINES.split_whitespace().count()
    );
}
