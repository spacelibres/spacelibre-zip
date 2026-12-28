//! Publish only the three exact artifacts from a single main branch Desktop run.
//! Without --publish this validates inputs and writes a local preview only.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{Cursor, Read},
    path::Path,
    process::Command,
};
use zip::ZipArchive;
#[path = "../../../src/delivery/channel.rs"]
mod channel;
#[path = "../../../src/delivery/patch.rs"]
mod patch;
mod patches;
mod portable;
mod setup;
fn check_launcher(stub: &[u8], input: &[u8], exe: &str) {
    let mut zip = ZipArchive::new(Cursor::new(input)).unwrap();
    for name in [
        exe.to_owned(),
        exe.replace("spacelibre-zip", "spacelibre-zip-mcp"),
    ] {
        let mut bytes = Vec::new();
        zip.by_name(&name).unwrap().read_to_end(&mut bytes).unwrap();
        let digest = checksum(&bytes);
        assert!(
            stub.windows(64).any(|w| w == digest.as_bytes()),
            "launcher does not pin {name}"
        );
    }
}
#[test]
#[ignore = "requires a local Windows Actions-style ZIP in SLZIP_INPUT"]
fn package_local() {
    let input = fs::read(env::var_os("SLZIP_INPUT").unwrap()).unwrap();
    let (portable, stub) = portable::build(&input, "spacelibre-zip.exe");
    check_launcher(&stub, &portable, "spacelibre-zip.exe");
    let (name, installer) = setup::build("Windows-X64", "0.1.58", &stub, &portable);
    println!(
        "{name} {} bytes, portable {} bytes",
        installer.len(),
        portable.len()
    );
    fs::write("local-setup.exe", installer).unwrap();
    fs::write("local-portable.zip", portable).unwrap();
}

const REPO: &str = "spacelibres/spacelibre-zip";
const PLATFORMS: [(&str, &str, &str); 3] = [
    (
        "Windows-X64",
        "Windows x64 · Intel / AMD",
        "spacelibre-zip.exe",
    ),
    (
        "macOS-Universal",
        "macOS 通用版 · Apple Silicon / Intel",
        "spacelibre-zip",
    ),
    ("Linux-X64", "Linux x64 · Intel / AMD", "spacelibre-zip"),
];

fn command(cmd: &str, args: &[&str]) -> Vec<u8> {
    let out = Command::new(cmd)
        .args(args)
        .output()
        .expect("cannot launch tool");
    assert!(
        out.status.success(),
        "{cmd} {} failed: {}",
        args[0],
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}
fn gh(args: &[&str]) -> String {
    String::from_utf8(command("gh", args)).unwrap()
}
fn api(path: &str) -> Value {
    serde_json::from_str(&gh(&["api", &format!("repos/{REPO}/{path}")])).unwrap()
}
fn source(sha: &str, path: &str) -> String {
    String::from_utf8(command("git", &["show", &format!("{sha}:{path}")])).unwrap()
}
fn version(text: &str) -> Option<[u32; 3]> {
    let v = text
        .split('.')
        .map(str::parse)
        .collect::<Result<Vec<u32>, _>>()
        .ok()?;
    v.try_into().ok()
}
fn checksum(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut output = String::with_capacity(64);
    for b in Sha256::digest(bytes) {
        write!(&mut output, "{b:02x}").unwrap();
    }
    output
}
fn validate_archive(bytes: &[u8], sha: &str, exe: &str) {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let server = exe.replace("spacelibre-zip", "spacelibre-zip-mcp");
    for name in [
        exe,
        &server,
        "LICENSE",
        "LZMS-NOTICE.md",
        "LGPL-2.1.txt",
        "VERSION",
        "skills/spacelibre-zip/SKILL.md",
        "docs/install.md",
        "docs/mcp.md",
        "docs/formats.tsv",
        "README.md",
    ] {
        let mut entry = zip.by_name(name).unwrap();
        assert!(entry.size() > 0);
        if name.ends_with(".md") || name.ends_with(".tsv") {
            let mut actual = String::new();
            entry.read_to_string(&mut actual).unwrap();
            assert_eq!(
                actual.replace("\r\n", "\n"),
                source(sha, name).replace("\r\n", "\n"),
                "{name}"
            );
        }
    }
    let mut version = String::new();
    zip.by_name("VERSION")
        .unwrap()
        .read_to_string(&mut version)
        .unwrap();
    assert!(
        source(sha, "Cargo.toml")
            .lines()
            .any(|l| l == format!("version = \"{}\"", version.trim()))
    );
    if self::version(version.trim()).unwrap() >= [0, 1, 57] {
        for name in ["OFL.txt", "CJK-OFL.txt"] {
            let mut text = String::new();
            zip.by_name(name)
                .unwrap()
                .read_to_string(&mut text)
                .unwrap();
            assert_eq!(
                text.replace("\r\n", "\n"),
                source(sha, &format!("assets/fonts/{name}")).replace("\r\n", "\n")
            );
        }
    }
    for name in zip.file_names() {
        let name = name.unwrap();
        assert!(
            !name.ends_with(".crate")
                && !name.ends_with(".rs")
                && !name.ends_with(".zip")
                && !name.starts_with("src/"),
            "source in distribution"
        );
    }
}

fn check_asset(asset: &Value, name: &str, hash: &str) {
    assert_eq!(asset["name"], name);
    assert_eq!(asset["state"], "uploaded");
    assert_eq!(
        asset["digest"],
        format!("sha256:{hash}"),
        "unexpected content for {name}"
    );
}

fn release(tag: &str) -> Option<Value> {
    let data = api("releases?per_page=100");
    data.as_array()
        .unwrap()
        .iter()
        .find(|v| v["tag_name"] == tag)
        .cloned()
}

fn tag_commit(tag: &str, sha: &str) {
    let remote = String::from_utf8(command(
        "git",
        &[
            "ls-remote",
            "origin",
            &format!("refs/tags/{tag}"),
            &format!("refs/tags/{tag}^{{}}"),
        ],
    ))
    .unwrap();
    if remote.trim().is_empty() {
        command(
            "git",
            &[
                "tag",
                "-a",
                tag,
                sha,
                "-m",
                &format!("SpaceLibre ZIP {tag}"),
            ],
        );
        command("git", &["push", "origin", &format!("refs/tags/{tag}")]);
    } else {
        assert!(
            remote
                .lines()
                .any(|l| l == format!("{sha}\trefs/tags/{tag}^{{}}")),
            "existing tag is not this annotated commit"
        );
    }
}

fn prior(v: &str, name: &str) -> Vec<u8> {
    let path = Path::new("target/official")
        .join(format!("v{v}"))
        .join(name);
    if path.is_file() {
        return fs::read(path).unwrap();
    }
    let url = format!("https://github.com/{REPO}/releases/download/v{v}/{name}");
    command(
        "curl",
        &[
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--retry",
            "4",
            "--proto",
            "=https",
            &url,
        ],
    )
}

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    assert!(
        args.len() == 1 || args.len() == 2 && args[1] == "--publish",
        "RUN_ID [--publish]"
    );
    let run_id = args[0].parse::<u64>().unwrap();
    let run = api(&format!("actions/runs/{run_id}"));
    assert_eq!(run["head_branch"], "main");
    assert_eq!(run["event"], "push");
    assert_eq!(run["path"], ".github/workflows/desktop.yml");
    let sha = run["head_sha"].as_str().unwrap();
    assert_eq!(sha.len(), 40);
    assert!(sha.bytes().all(|b| b.is_ascii_hexdigit()));
    if run["conclusion"] != "success" {
        // In CI the final release job is part of the run being verified.
        assert_eq!(env::var("GITHUB_RUN_ID").unwrap(), run_id.to_string());
        assert_eq!(env::var("GITHUB_SHA").unwrap(), sha);
        assert_eq!(run["status"], "in_progress");
    }
    let manifest = source(sha, "Cargo.toml");
    let v = manifest
        .lines()
        .find_map(|l| l.strip_prefix("version = \"")?.strip_suffix('"'))
        .unwrap();
    let number = version(v).unwrap();
    let tag = format!("v{v}");
    let changelog = source(sha, "CHANGELOG.md").replace("\r\n", "\n");
    let changes = changelog
        .split_once(&format!("\n## {v}\n"))
        .expect("missing changelog")
        .1
        .split("\n## ")
        .next()
        .unwrap()
        .trim();
    assert!(!changes.is_empty());
    let dir = Path::new("target/releases").join(&tag);
    fs::create_dir_all(&dir).unwrap();
    let url = format!("https://github.com/{REPO}/releases/download/{tag}");
    let mut notes = format!(
        "## 本版更新 · Changes\n\n{changes}\n\n## 选择下载 · Downloads\n\n| 平台 · Platform | 快捷安装 · Setup | 便携包 · Portable ZIP | 便携版启动文件 · Launch |\n| --- | --- | --- | --- |\n"
    );
    let list = api(&format!("actions/runs/{run_id}/artifacts"));
    let artifacts = list["artifacts"].as_array().unwrap();
    let mut files = Vec::new();
    let mut sums = String::new();
    let key = if args.len() == 2 {
        let secret = env::var("ZIP_CHANNEL_ED25519").expect("missing signing material");
        assert!(secret.len() == 64 && secret.bytes().all(|x| x.is_ascii_hexdigit()));
        let key = ed25519_dalek::SigningKey::from_bytes(&std::array::from_fn(|i| {
            u8::from_str_radix(&secret[i * 2..i * 2 + 2], 16).unwrap()
        }));
        assert_eq!(key.verifying_key().as_bytes(), channel::KEY);
        Some(key)
    } else {
        None
    };
    let previous = changelog
        .lines()
        .filter_map(|s| s.strip_prefix("## "))
        .find(|s| version(s).is_some_and(|n| n < number && n >= [0, 1, 59]));
    let baseline = previous.map(|old| {
        let index = channel::verified(
            &prior(old, "SHA256SUMS.txt"),
            &prior(old, "SHA256SUMS.txt.sig"),
        )
        .unwrap();
        assert_eq!(index.version, old);
        index
    });
    for (platform, description, exe) in PLATFORMS {
        let id = format!("spacelibre-zip-{platform}");
        let mut matches = artifacts.iter().filter(|a| a["name"] == id);
        let a = matches.next().expect("missing platform");
        assert!(matches.next().is_none());
        assert_eq!(a["expired"], false);
        assert_eq!(a["workflow_run"]["head_sha"], sha);
        let name = format!("{id}-{v}.zip");
        let cached = Path::new("target").join(&name);
        let bytes = if cached.is_file() {
            fs::read(cached).unwrap()
        } else {
            command(
                "gh",
                &[
                    "api",
                    &format!(
                        "repos/{REPO}/actions/artifacts/{}/zip",
                        a["id"].as_u64().unwrap()
                    ),
                ],
            )
        };
        assert_eq!(a["digest"], format!("sha256:{}", checksum(&bytes)));
        validate_archive(&bytes, sha, exe);
        let (bytes, starter) = portable::build(&bytes, exe);
        check_launcher(&starter, &bytes, exe);
        validate_archive(&bytes, sha, exe);
        let hash = checksum(&bytes);
        if let Some(index) = &baseline {
            let old_name = format!("{id}-{}.zip", index.version);
            let old = prior(&index.version, &old_name);
            assert_eq!(checksum(&old), index.files[&old_name]);
            // In preview mode the throwaway signature never leaves memory.
            let test_key = ed25519_dalek::SigningKey::from_bytes(&[7; 32]);
            let delta = patches::build(&old, &bytes, key.as_ref().unwrap_or(&test_key));
            let diff = format!("{id}-{}-to-{v}.delta", index.version);
            println!("{diff} {} / {} bytes", delta.len(), bytes.len());
            if key.is_some() && delta.len() < bytes.len() {
                fs::write(dir.join(&diff), &delta).unwrap();
                files.push((diff, checksum(&delta)));
            }
        }
        let (installer, package) = setup::build(platform, v, &starter, &bytes);
        let setup_hash = checksum(&package);
        fs::write(dir.join(&installer), package).unwrap();
        sums.push_str(&format!("{setup_hash}  {installer}\n"));
        fs::write(dir.join(&name), bytes).unwrap();
        sums.push_str(&format!("{hash}  {name}\n"));
        notes.push_str(&format!(
            "| {description} | [安装 · Setup]({url}/{installer}) | [{name}]({url}/{name}) | `{exe}` |\n"
        ));
        files.push((installer, setup_hash));
        files.push((name, hash));
    }
    let checks = "SHA256SUMS.txt";
    if let Some(key) = key {
        use ed25519_dalek::Signer;
        let sig = key.sign(sums.as_bytes()).to_bytes();
        let name = "SHA256SUMS.txt.sig";
        fs::write(dir.join(name), sig).unwrap();
        files.push((name.into(), checksum(&sig)));
    }
    files.push((checks.to_string(), checksum(sums.as_bytes())));
    fs::write(dir.join(checks), sums).unwrap();
    notes.push_str(&format!("\n安装版 · Windows 运行 .exe，Linux 给 .run 添加执行权限后运行，macOS 解压 .app.zip 后打开 SpaceLibre ZIP Setup。确认后安装到当前用户，添加右键压缩，启动应用。自动下载变化的数据，校验后空闲时自动重启。`.delta` 文件由更新器自动使用，无需手动下载。Windows 11 可在“显示更多选项”里找到压缩。\n\nSetup installs for the current user with automatic differential updates and restart when idle. The updater handles `.delta` files automatically. Run the .exe on Windows, make the .run executable on Linux, or unpack .app.zip on macOS. Windows setup is unsigned. [安装与更新说明](https://github.com/{REPO}/blob/{tag}/docs/install.md)\n\n便携版 · 下载对应系统的便携 ZIP，解压到新目录后启动上表中的文件。每个包均含桌面版、MCP、Skill 和许可说明，不含源码。源码独立提供，见下方 Source code。\n\nExtract the ZIP for your platform. On macOS and Linux, if needed, run `chmod +x spacelibre-zip spacelibre-zip-mcp` in the extracted folder. macOS uses ad hoc signing, without notarization. No Windows ARM64 or Linux ARM64 binaries in this release.\n\n[官网独立下载](https://zip.spacelibre.cn/) · [SHA-256 校验清单]({url}/{checks}) · [Ed25519 签名]({url}/{checks}.sig) · [构建记录](https://github.com/{REPO}/actions/runs/{run_id}) · [支持范围](https://github.com/{REPO}/blob/{tag}/docs/README.md) · [提交](https://github.com/{REPO}/commit/{sha})\n"));
    let preview = dir.join("notes.md");
    fs::write(&preview, &notes).unwrap();
    println!("{tag} {sha} validated {} assets", files.len());
    if args.len() == 1 {
        return;
    }
    tag_commit(&tag, sha);
    let mut state = release(&tag);
    if state.is_none() {
        gh(&[
            "release",
            "create",
            &tag,
            "--repo",
            REPO,
            "--draft",
            "--verify-tag",
            "--target",
            sha,
            "--title",
            &format!("SpaceLibre ZIP {tag}"),
            "--notes-file",
            preview.to_str().unwrap(),
        ]);
        for seconds in [1, 2, 4, 8, 16] {
            std::thread::sleep(std::time::Duration::from_secs(seconds));
            state = release(&tag);
            if state.is_some() {
                break;
            }
        }
    }
    let draft = state.expect("GitHub has not made the new draft visible yet");
    if draft["draft"] == true {
        assert_eq!(draft["target_commitish"], sha);
        assert_eq!(
            draft["body"].as_str().unwrap().replace("\r\n", "\n").trim(),
            notes.trim()
        );
    }
    let assets = draft["assets"].as_array().unwrap();
    for (name, hash) in &files {
        if let Some(a) = assets.iter().find(|a| a["name"] == *name) {
            check_asset(a, name, hash);
        } else {
            assert_eq!(draft["draft"], true, "never modify a published version");
            gh(&[
                "release",
                "upload",
                &tag,
                "--repo",
                REPO,
                dir.join(name).to_str().unwrap(),
            ]);
        }
    }
    let resource = format!("releases/{}", draft["id"].as_u64().unwrap());
    let mut checked = api(&resource);
    for seconds in [1, 2, 4, 8, 16] {
        if checked["assets"].as_array().unwrap().len() >= files.len() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(seconds));
        checked = api(&resource);
    }
    let uploaded = checked["assets"].as_array().unwrap();
    assert_eq!(uploaded.len(), files.len());
    for (name, hash) in &files {
        check_asset(
            uploaded.iter().find(|a| a["name"] == *name).unwrap(),
            name,
            hash,
        );
    }
    if checked["draft"] == true {
        assert_eq!(
            checked["body"]
                .as_str()
                .unwrap()
                .replace("\r\n", "\n")
                .trim(),
            notes.trim()
        );
        let all = api("releases?per_page=100");
        let newer = all
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["draft"] == false && r["prerelease"] == false)
            .filter_map(|r| version(r["tag_name"].as_str()?.strip_prefix('v')?))
            .any(|other| other > number);
        gh(&[
            "release",
            "edit",
            &tag,
            "--repo",
            REPO,
            "--draft=false",
            if newer { "--latest=false" } else { "--latest" },
        ]);
    }
    let published = api(&format!("releases/tags/{tag}"));
    assert_eq!(published["draft"], false);
    assert_eq!(published["assets"].as_array().unwrap().len(), files.len());
    println!("{}", published["html_url"]);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numeric_order() {
        assert!(version("0.1.100") > version("0.1.99"));
        for invalid in ["0.1", "0.1.0.1", "0.1.1/path", "0.1.beta"] {
            assert!(version(invalid).is_none());
        }
    }
    #[test]
    #[should_panic]
    fn mismatched_upload() {
        check_asset(
            &serde_json::json!({"name":"a","digest":"sha256:bad","state":"uploaded"}),
            "a",
            "good",
        );
    }
}
