# SpaceLibre ZIP website

The static site and download origin are served by Caddy at https://zip.spacelibre.cn. The web language chooser uses local translations, browser preferences, the lang query parameter and a saved selection. No third-party fonts, translation services, analytics or GitHub requests are needed for downloads.

## Release flow

The release tool signs the exact bytes of SHA256SUMS.txt with Ed25519. The raw 32-byte verification key is release.pub in the repository root. The mirror and desktop both compile in the key and validate the six canonical versioned names. Do not put signing material on the web server. The desktop checks the official mirror first and uses the fixed GitHub repository on transport failure. A failed integrity check stops activation.

Deploy public/ and release.pub into /srv/spacelibre-zip. Build the receiver with cargo build --manifest-path tools/site/Cargo.toml --release --locked on Linux. Install the binary as /usr/local/libexec/zip-mirror. Use the dedicated zip-mirror system user, the supplied service unit and a root-only webhook credential under /etc/zip-mirror/webhook with no trailing newline. Include zip.caddy in the existing Caddy configuration after checking for domain conflicts. Validate the combined configuration before reload.

Configure the GitHub repository release webhook with JSON, certificate verification and the matching secret. The receiver listens on loopback only. Authenticated ping and published, released or edited release events enqueue a refresh and receive HTTP 202. The receiver ignores user-supplied URLs, re-reads the stable release via the fixed GitHub API, validates the signature and checks the size and SHA-256 of each file. Only an intact release is published under /releases/vX.Y.Z/. The latest link is replaced atomically. The worker rechecks 90 seconds after a webhook burst so a cached GitHub latest response does not delay publication. Polling reconciles missed events every 15 minutes and retries failed refreshes after 90 seconds. The release origin must support byte ranges without content transformation. Check for HTTP 206 and the exact Content-Range on the versioned portable ZIP. An unavailable upstream does not remove the last verified version.

## Checks

Run cargo test --manifest-path tools/site/Cargo.toml --release --locked on Linux. Check webhook deliveries for HTTP 202 and reject unsigned requests with HTTP 403. Compare /releases/latest/index.json with the official release. Verify each direct HTTPS download and the detached signature. In the browser check the installer and portable tabs, small screens and right-to-left layouts with GitHub blocked. Run the desktop language test to compare the website codes with the desktop list. Versions 0.1.55 and 0.1.56 have four desktop languages. Starting with 0.1.57, setup and desktop use the same 32 languages as the website.
