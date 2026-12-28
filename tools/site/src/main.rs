//! Loopback webhook receiver. Payloads can request a refresh only. The public
//! repository and the pinned signing key are independent of webhook input.
#[path = "../../../src/delivery/channel.rs"]
mod channel;
mod events;
use events::{Message, Version};
#[path = "../../../src/delivery/patch_sig.rs"]
mod patch_sig;
use hmac::{Hmac, KeyInit, Mac};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{Read, Write},
    os::unix::fs::symlink,
    path::Path,
    sync::{Arc, mpsc},
    time::Duration,
};
use tiny_http::{Method, Response, Server};
const API: &str = "https://api.github.com/repos/spacelibres/spacelibre-zip/releases";
const DOWNLOAD: &str = "https://github.com/spacelibres/spacelibre-zip/releases/download";
const MAX: u64 = 192 << 20;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn authenticate(key: &[u8], body: &[u8], header: &str) -> bool {
    let Some(hex) = header.strip_prefix("sha256=") else {
        return false;
    };
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    let tag: [u8; 32] =
        std::array::from_fn(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap());
    let mut mac = Hmac::<Sha256>::new_from_slice(key).unwrap();
    mac.update(body);
    mac.verify_slice(&tag).is_ok()
}
fn accept(kind: &str, body: &[u8]) -> Result<Option<Version>> {
    let data: Value = serde_json::from_slice(body)?;
    if data["repository"]["full_name"] != "spacelibres/spacelibre-zip" {
        return Err("unexpected repository".into());
    }
    if kind == "ping" {
        return Ok(Some([0; 3]));
    }
    if kind != "release" {
        return Err("unexpected event".into());
    }
    let r = &data["release"];
    if !matches!(
        data["action"].as_str(),
        Some("published" | "released" | "edited")
    ) || r["draft"] != false
        || r["prerelease"] != false
    {
        return Ok(None);
    }
    let v = r["tag_name"]
        .as_str()
        .and_then(|s| s.strip_prefix('v'))
        .ok_or("no version")?;
    Ok(Some(channel::number(v)?))
}
fn published(base: &Path) -> Option<Version> {
    let dest = fs::read_link(base.join("releases/latest")).ok()?;
    channel::number(dest.to_str()?.strip_prefix('v')?).ok()
}
fn request(client: &ureq::Agent, url: &str, binary: bool) -> Result<impl Read + use<>> {
    let accept = if binary {
        "application/octet-stream"
    } else {
        "application/vnd.github+json"
    };
    let response = client.get(url).header("Accept", accept).call()?;
    if response.status() != 200 {
        return Err("Unexpected status".into());
    }
    Ok(response.into_body().into_reader())
}
fn check_size(name: &str, size: u64) -> Result<()> {
    // The detached index and its signature are small. A delta has its own
    // signature and must also be smaller than the corresponding archive.
    let max = match name {
        "SHA256SUMS.txt" | "SHA256SUMS.txt.sig" => 8192,
        _ => MAX,
    };
    if size == 0 || size > max {
        return Err(format!("invalid asset size for {name}: {size}").into());
    }
    Ok(())
}
fn get(
    client: &ureq::Agent,
    version: &str,
    assets: &[Value],
    name: &str,
    dir: &Path,
    expected: Option<&str>,
) -> Result<(String, u64)> {
    let entry = assets
        .iter()
        .find(|a| a["name"] == name && a["state"] == "uploaded")
        .ok_or("missing asset")?;
    let size = entry["size"].as_u64().ok_or("no size")?;
    check_size(name, size)?;
    let mut file = fs::File::create_new(dir.join(name))?;
    // Only use the API for metadata. Construct release URLs locally from
    // the validated version and allowlisted names, never webhook URLs.
    let url = format!("{DOWNLOAD}/v{version}/{name}");
    let mut input = request(client, &url, true)?.take(size + 1);
    let mut hash = Sha256::new();
    let mut n = 0u64;
    let mut buf = [0; 65536];
    loop {
        let got = input.read(&mut buf)?;
        if got == 0 {
            break;
        }
        n += got as u64;
        hash.update(&buf[..got]);
        file.write_all(&buf[..got])?;
    }
    let mut hex = String::with_capacity(64);
    for b in hash.finalize() {
        use std::fmt::Write;
        write!(hex, "{b:02x}")?;
    }
    if n != size || entry["digest"] != format!("sha256:{hex}") || expected.is_some_and(|s| s != hex)
    {
        return Err("digest/size mismatch".into());
    }
    file.sync_all()?;
    Ok((hex, size))
}
fn sync(base: &Path, wanted: Version) -> Result<()> {
    let tls = ureq::tls::TlsConfig::builder()
        .unversioned_rustls_crypto_provider(Arc::new(rustls_rustcrypto::provider()))
        .build();
    let client: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .user_agent("SpaceLibre-ZIP-mirror/1")
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .into();
    // Revalidate the origin even when several webhook events share a stale
    // CDN response. The parameter is generated locally, never from the event.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    let data: Value = serde_json::from_reader(
        request(&client, &format!("{API}/latest?refresh={now}"), false)?.take(2 << 20),
    )?;
    let version = data["tag_name"]
        .as_str()
        .and_then(|n| n.strip_prefix('v'))
        .ok_or("no tag")?;
    let new = channel::number(version)?;
    if new < wanted {
        return Err("GitHub latest has not reached the published tag".into());
    }
    if data["draft"] != false || data["prerelease"] != false || new < [0, 1, 55] {
        return Err("not a signed stable release".into());
    }
    let public = base.join("releases");
    fs::create_dir_all(&public)?;
    let latest = public.join("latest");
    if let Ok(link) = fs::read_link(&latest) {
        let old = link
            .to_str()
            .and_then(|s| s.strip_prefix('v'))
            .ok_or("invalid link")?;
        if channel::number(old)? >= new {
            return Ok(());
        }
    }
    let assets = data["assets"].as_array().ok_or("no files")?;
    let tmp = tempfile::Builder::new()
        .prefix("incoming-")
        .tempdir_in(base)?;
    let dir = tmp.path();
    for name in ["SHA256SUMS.txt", "SHA256SUMS.txt.sig"] {
        get(&client, version, assets, name, dir, None)?;
    }
    let signed = channel::verified(
        &fs::read(dir.join("SHA256SUMS.txt"))?,
        &fs::read(dir.join("SHA256SUMS.txt.sig"))?,
    )?;
    if signed.version != version {
        return Err("signed version mismatch".into());
    }
    let mut files = vec![];
    for (name, digest) in signed.files {
        let (hash, size) = get(&client, version, assets, &name, dir, Some(&digest))?;
        if let Some(prefix) = name.strip_suffix(&format!("-{version}.zip")) {
            let from = format!("{prefix}-");
            let to = format!("-to-{version}.delta");
            let mut found = false;
            for asset in assets {
                let Some(patch) = asset["name"].as_str() else {
                    continue;
                };
                let Some(old) = patch.strip_prefix(&from).and_then(|s| s.strip_suffix(&to)) else {
                    continue;
                };
                if found
                    || channel::number(old)? >= new
                    || asset["size"].as_u64().unwrap_or(MAX) >= size
                {
                    return Err("invalid patch identity or size".into());
                }
                found = true;
                get(&client, version, assets, patch, dir, None)?;
                patch_sig::verify(&fs::read(dir.join(patch))?, &digest, channel::KEY)?;
                println!("verified {patch}");
            }
        }
        files.push(json!({"name":name,"size":size,"sha256":hash}));
    }
    let meta = json!({"version":version,"published":data["published_at"],"files":files});
    fs::write(dir.join("index.json"), serde_json::to_vec(&meta)?)?;
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o755))?;
    let tag = format!("v{version}");
    let destination = public.join(&tag);
    if destination.try_exists()? {
        return Err("version already exists, refusing replacement".into());
    }
    fs::rename(dir, destination)?;
    let pending = base.join("latest-next");
    if pending.is_symlink() {
        fs::remove_file(&pending)?;
    }
    symlink(&tag, &pending)?;
    fs::rename(pending, latest)?;
    println!("published {tag} after signature and six digest checks");
    Ok(())
}
fn main() -> Result<()> {
    let root = env::var_os("STATE_DIRECTORY").ok_or("missing state directory")?;
    let key = fs::read(
        Path::new(&env::var_os("CREDENTIALS_DIRECTORY").ok_or("missing credentials")?)
            .join("webhook"),
    )?;
    if key.len() < 32 {
        return Err("invalid key".into());
    }
    let server = Server::http("127.0.0.1:18766")?;
    let hub = events::start(published(Path::new(&root)));
    let notify = hub.clone();
    let (tx, rx) = mpsc::sync_channel::<Version>(32);
    std::thread::spawn(move || {
        let base = Path::new(&root);
        // Recover once at service startup. After that, block on authenticated
        // events. Only a failed delivery has a finite retry budget.
        let mut wanted = [0; 3];
        loop {
            if wanted == [0; 3] || published(base) < Some(wanted) {
                for delay in [5, 30, 120, 600, 0] {
                    match sync(base, wanted) {
                        Ok(()) => {
                            if let Some(v) = published(base) {
                                let _ = notify.send(Message::Published(v));
                            }
                            break;
                        }
                        Err(e) => eprintln!("mirror refresh failed: {e}"),
                    }
                    if delay == 0 {
                        break;
                    }
                    if let Ok(v) = rx.recv_timeout(Duration::from_secs(delay)) {
                        wanted = wanted.max(v);
                    }
                }
            }
            let Ok(v) = rx.recv() else { return };
            wanted = rx.try_iter().fold(v, Version::max);
        }
    });
    for mut req in server.incoming_requests() {
        if req.method() == &Method::Get && req.url() == "/events/releases" {
            use mpsc::TrySendError::{Disconnected, Full};
            if let Err(Full(Message::Subscribe(req)) | Disconnected(Message::Subscribe(req))) =
                hub.try_send(Message::Subscribe(req))
            {
                let _ = req.respond(Response::empty(503));
            }
            continue;
        }
        if req.method() != &Method::Post || req.url() != "/hooks/github" {
            let _ = req.respond(Response::empty(404));
            continue;
        }
        let mut body = vec![];
        if req
            .as_reader()
            .take(1024 * 1024 + 1)
            .read_to_end(&mut body)
            .is_err()
            || body.len() > 1024 * 1024
        {
            let _ = req.respond(Response::empty(413));
            continue;
        }
        let header = |name: &'static str| {
            req.headers()
                .iter()
                .find(|h| h.field.equiv(name))
                .map(|h| h.value.as_str())
                .unwrap_or("")
        };
        let kind = header("X-GitHub-Event");
        let code = if !authenticate(&key, &body, header("X-Hub-Signature-256")) {
            403
        } else {
            match accept(kind, &body) {
                Err(_) => 400,
                Ok(None) => 204,
                Ok(Some(v)) if tx.try_send(v).is_ok() => {
                    println!("authenticated {kind} {v:?}");
                    202
                }
                Ok(Some(_)) => 503,
            }
        };
        let _ = req.respond(Response::empty(code));
    }
    Ok(())
}
#[test]
fn site_catalog_and_tour_follow_the_product() {
    assert!(
        include_str!("../public/formats.tsv")
            .lines()
            .eq(include_str!("../../../docs/formats.tsv").lines())
    );
    let guide = include_str!("../public/guide.js");
    let map: Value = serde_json::from_str(&format!(
        "{{{}}}",
        guide
            .split_once('{')
            .unwrap()
            .1
            .trim_end()
            .trim_end_matches("};")
            .trim_end()
            .trim_end_matches(',')
    ))
    .unwrap();
    let codes: Vec<_> = include_str!("../public/languages.js")
        .lines()
        .filter_map(|line| line.strip_prefix('\'')?.split_once("':").map(|p| p.0))
        .collect();
    assert_eq!(codes.len(), map.as_object().unwrap().len());
    assert_eq!(codes.len(), 228);
    for code in codes {
        let text = map[code].as_str().unwrap();
        assert_eq!(text.split('|').count(), 33, "{code}");
        assert!(text.split('|').all(|s| !s.trim().is_empty()), "{code}");
    }
}
#[test]
fn signed_deltas_have_binary_limits() {
    let patch = "spacelibre-zip-Windows-X64-0.1.59-to-0.1.60.delta";
    assert!(check_size(patch, 1_695_076).is_ok());
    assert!(check_size(patch, MAX + 1).is_err());
    assert!(check_size(patch, 0).is_err());
    for name in ["SHA256SUMS.txt", "SHA256SUMS.txt.sig"] {
        assert!(check_size(name, 8192).is_ok());
        assert!(check_size(name, 8193).is_err());
    }
}
#[test]
fn reject_forged_or_unrelated() {
    let msg = br#"{"action":"published","repository":{"full_name":"spacelibres/spacelibre-zip"},"release":{"tag_name":"v0.1.61","draft":false,"prerelease":false}}"#;
    let mut mac = Hmac::<Sha256>::new_from_slice(b"fixture").unwrap();
    mac.update(msg);
    let mut tag = "sha256=".to_owned();
    for b in mac.finalize().into_bytes() {
        use std::fmt::Write;
        write!(tag, "{b:02x}").unwrap()
    }
    assert!(authenticate(b"fixture", msg, &tag));
    assert_eq!(accept("release", msg).unwrap(), Some([0, 1, 61]));
    for field in ["draft", "prerelease"] {
        let mut data: Value = serde_json::from_slice(msg).unwrap();
        data["release"][field] = json!(true);
        assert_eq!(
            accept("release", &serde_json::to_vec(&data).unwrap()).unwrap(),
            None
        );
    }
    assert!(!authenticate(b"fixture", b"changed", &tag));
    assert!(!authenticate(b"fixture", msg, "sha256=00"));
    assert!(accept("push", msg).is_err());
    assert!(
        accept(
            "release",
            br#"{"action":"published","repository":{"full_name":"elsewhere"}}"#
        )
        .is_err()
    );
}
