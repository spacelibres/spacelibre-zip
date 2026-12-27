//! Only the stable release of the upstream repository is trusted. Never follow a
//! URL supplied by a release body, an archive, or a file in the working directory.
use super::*;
use serde::Deserialize;
use std::time::Duration;

const API: &str = "https://api.github.com/repos/spacelibres/spacelibre-zip/releases";
#[cfg(windows)]
const PLATFORM: &str = "Windows-X64";
#[cfg(target_os = "linux")]
const PLATFORM: &str = "Linux-X64";
#[cfg(target_os = "macos")]
const PLATFORM: &str = "macOS-Universal";
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    prerelease: bool,
    draft: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    id: u64,
    name: String,
    state: String,
    size: u64,
    digest: Option<String>,
}
impl Release {
    fn select(&self, current: &str) -> io::Result<Option<(&str, &Asset)>> {
        if self.prerelease || self.draft {
            return Ok(None);
        }
        let v = self.tag_name.strip_prefix('v').ok_or_else(invalid)?;
        if version(v)? <= version(current)? {
            return Ok(None);
        }
        let name = format!("spacelibre-zip-{PLATFORM}-{v}.zip");
        let mut list = self.assets.iter().filter(|a| a.name == name);
        let a = list.next().ok_or_else(invalid)?;
        if list.next().is_some()
            || a.state != "uploaded"
            || a.id == 0
            || !(1..=LIMIT).contains(&a.size)
        {
            return Err(invalid());
        }
        a.sha()?;
        Ok(Some((v, a)))
    }
}
impl Asset {
    fn sha(&self) -> io::Result<&str> {
        self.digest
            .as_deref()
            .and_then(|d| d.strip_prefix("sha256:"))
            .filter(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
            .ok_or_else(invalid)
    }
}
fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .unversioned_rustls_crypto_provider(std::sync::Arc::new(rustls_rustcrypto::provider()))
        .build();
    ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(4)
        .tls_config(tls)
        .user_agent(concat!("SpaceLibre-ZIP/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Some(Duration::from_secs(12)))
        .timeout_recv_response(Some(Duration::from_secs(25)))
        .timeout_global(Some(Duration::from_secs(1800)))
        .build()
        .into()
}
fn get(url: &str, limit: u64, accept: &str) -> io::Result<Vec<u8>> {
    let mut response = agent()
        .get(url)
        .header("Accept", accept)
        .call()
        .map_err(io::Error::other)?;
    if response.status() != 200 {
        return Err(invalid());
    }
    response
        .body_mut()
        .with_config()
        .limit(limit + 1)
        .read_to_vec()
        .map_err(io::Error::other)
}
const MIRROR: &str = "https://zip.spacelibre.cn/releases";
fn mirror(current: &str) -> io::Result<Option<Offer>> {
    let sums = get(
        &format!("{MIRROR}/latest/SHA256SUMS.txt"),
        8192,
        "application/octet-stream",
    )?;
    let sig = get(
        &format!("{MIRROR}/latest/SHA256SUMS.txt.sig"),
        64,
        "application/octet-stream",
    )?;
    let index = channel::verified(&sums, &sig)?;
    if version(&index.version)? <= version(current)? {
        return Ok(None);
    }
    let name = format!("spacelibre-zip-{PLATFORM}-{}.zip", index.version);
    let digest = index.files.get(&name).ok_or_else(invalid)?;
    Ok(Some(Offer {
        version: index.version,
        sha: digest.clone(),
        asset: None,
    }))
}
fn prefer_mirror<T>(
    primary: io::Result<T>,
    secondary: impl FnOnce() -> io::Result<T>,
) -> io::Result<T> {
    match primary {
        Err(e) if e.kind() != io::ErrorKind::InvalidData => secondary(),
        other => other,
    }
}
pub(super) fn fetch(current: &str) -> io::Result<Option<Offer>> {
    prefer_mirror(mirror(current), || github(current))
}
fn github(current: &str) -> io::Result<Option<Offer>> {
    let metadata = get(
        &format!("{API}/latest"),
        2 << 20,
        "application/vnd.github+json",
    )?;
    if metadata.len() > 2 << 20 {
        return Err(invalid());
    }
    let release: Release = serde_json::from_slice(&metadata)?;
    let Some((version, asset)) = release.select(current)? else {
        return Ok(None);
    };
    let small = |name: &str| -> io::Result<Vec<u8>> {
        let entry = release
            .assets
            .iter()
            .find(|x| x.name == name && x.state == "uploaded" && x.size <= 8192)
            .ok_or_else(invalid)?;
        get(
            &format!("{API}/assets/{}", entry.id),
            8192,
            "application/octet-stream",
        )
    };
    let index = channel::verified(&small("SHA256SUMS.txt")?, &small("SHA256SUMS.txt.sig")?)?;
    if index.version != version
        || index.files.get(&asset.name).map(String::as_str) != Some(asset.sha()?)
    {
        return Err(invalid());
    }
    Ok(Some(Offer {
        version: version.into(),
        sha: asset.sha()?.into(),
        asset: Some((asset.id, asset.size)),
    }))
}
#[derive(Clone, Debug)]
pub(super) struct Offer {
    pub version: String,
    sha: String,
    asset: Option<(u64, u64)>,
}
impl Offer {
    #[cfg(feature = "preview")]
    pub(super) fn preview() -> Self {
        Self {
            version: VERSION.into(),
            sha: String::new(),
            asset: None,
        }
    }
    fn transfer(&self, dir: &Path) -> io::Result<Package> {
        let v = &self.version;
        let url = match self.asset {
            Some((id, _)) => format!("{API}/assets/{id}"),
            None => format!("{MIRROR}/v{v}/spacelibre-zip-{PLATFORM}-{v}.zip"),
        };
        let client = agent();
        let mut transferred = 0;
        let result = delta::rebuild(dir, v, &self.sha, |range| {
            let part = format!("{}-{}", range.start, range.end - 1);
            let mut response = client
                .get(&url)
                .header("Accept", "application/octet-stream")
                .header("Accept-Encoding", "identity")
                .header("Range", format!("bytes={part}"))
                .call()
                .map_err(io::Error::other)?;
            // Never silently replace a range request by a full download.
            if response.status() != 206 {
                return Err(invalid());
            }
            let total = response
                .headers()
                .get("Content-Range")
                .and_then(|h| h.to_str().ok())
                .and_then(|s| s.strip_prefix(&format!("bytes {part}/")))
                .and_then(|s| s.parse::<usize>().ok())
                .ok_or_else(invalid)?;
            if range.end > total
                || total > LIMIT as usize
                || self.asset.is_some_and(|(_, n)| n != total as u64)
            {
                return Err(invalid());
            }
            let bytes = response
                .body_mut()
                .with_config()
                .limit(range.len() as u64 + 1)
                .read_to_vec()
                .map_err(io::Error::other)?;
            transferred += bytes.len();
            Ok((total, bytes))
        })?;
        #[cfg(test)]
        eprintln!(
            "transferred {transferred} of {} ZIP bytes",
            result.bytes.len()
        );
        debug_assert_eq!(result.bytes.len().max(transferred), result.bytes.len());
        Ok(result)
    }
    pub(super) fn download(self) -> io::Result<Ready> {
        let base = root()?;
        let dir = base.join(format!("v{VERSION}")).join(BIN_DIR);
        let package = if self.asset.is_none() {
            prefer_mirror(self.transfer(&dir), || {
                let other = github(VERSION)?.ok_or_else(invalid)?;
                if self.sha != other.sha || self.version != other.version {
                    return Err(invalid());
                }
                other.transfer(&dir)
            })?
        } else {
            self.transfer(&dir)?
        };
        package.stage(&base)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_never_start_a_transfer() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut updater = Updater {
            pending: Some(rx),
            ..Updater::empty()
        };
        tx.send(Ok(Event::Checked(Some(Offer {
            version: "1.2.3".into(),
            sha: String::new(),
            asset: None,
        }))))
        .unwrap();
        let ctx = eframe::egui::Context::default();
        for idle in [true, false, true] {
            assert!(!updater.poll(&ctx, idle, Lang::En, None).unwrap());
            assert_eq!(updater.version(), Some("1.2.3"));
            assert!(!updater.downloading() && !updater.waiting() && updater.pending.is_none());
        }
    }
    #[test]
    fn mirror_first_and_no_retry_on_failed_integrity() {
        assert_eq!(
            prefer_mirror(Ok(1), || panic!("unneeded fallback")).unwrap(),
            1
        );
        assert_eq!(
            prefer_mirror(Err(io::ErrorKind::TimedOut.into()), || Ok(2)).unwrap(),
            2
        );
        assert!(prefer_mirror::<u32>(Err(invalid()), || panic!("must fail closed")).is_err());
    }
    #[test]
    fn stable_platform_only() {
        let mut r = Release {
            tag_name: "v0.1.100".into(),
            prerelease: false,
            draft: false,
            assets: vec![Asset {
                id: 1,
                name: format!("spacelibre-zip-{PLATFORM}-0.1.100.zip"),
                state: "uploaded".into(),
                size: 8,
                digest: Some(format!("sha256:{}", "a".repeat(64))),
            }],
        };
        assert!(r.select("0.1.99").unwrap().is_some());
        assert!(r.select("0.1.100").unwrap().is_none());
        assert!(r.select("0.2.0").unwrap().is_none());
        r.prerelease = true;
        assert!(r.select("0.1.99").unwrap().is_none());
        r.prerelease = false;
        r.assets[0].digest = None;
        assert!(r.select("0.1.99").is_err());
        r.assets[0].name = "elsewhere.zip".into();
        assert!(r.select("0.1.99").is_err());
        r.tag_name = "v../../file".into();
        assert!(r.select("0.1.99").is_err());
    }
    #[test]
    #[ignore = "live public release download, never installs or executes"]
    fn download_from_website() {
        let p = mirror("0.0.0").unwrap().unwrap();
        let d = tempfile::tempdir().unwrap();
        assert!(
            p.transfer(d.path())
                .unwrap()
                .stage(d.path())
                .unwrap()
                .exe
                .is_file()
        );
    }
    #[test]
    #[ignore = "live signed public release download"]
    fn download_current_release() {
        let current = std::env::var("ZIP_UPGRADE_FROM").unwrap_or_else(|_| "0.0.0".into());
        let p = fetch(&current).unwrap().unwrap();
        assert!(version(&p.version).unwrap() > version(&current).unwrap());
        let d = tempfile::tempdir().unwrap();
        let local = std::env::var_os("ZIP_BASE_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| d.path().to_path_buf());
        let ready = p.transfer(&local).unwrap().stage(d.path()).unwrap();
        assert!(ready.exe.is_file());
        println!(
            "Verified and staged {} from the public release",
            ready.version
        );
    }
}
