// Embed the official mark in Explorer as well as the live window.
#[cfg(windows)]
fn main() {
    use resvg::usvg;
    use std::{env, fs, path::PathBuf};
    // cfg(windows) describes the build script host, not the target binary.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let themes: serde_json::Value =
        serde_json::from_str(include_str!("assets/palette-tokens.json")).unwrap();
    let c = &themes[0]["colors"];
    let svg = include_str!("assets/icon-primary.svg")
        .replace("#002044", c["planetOnLight"].as_str().unwrap())
        .replace("#007bff", c["primaryOnLight"].as_str().unwrap());
    let tree = usvg::Tree::from_str(&svg, &Default::default()).unwrap();
    let sizes = [16u32, 24, 32, 48, 64, 128, 256];
    let mut ico = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut images = Vec::new();
    for n in sizes {
        let mut pix = tiny_skia::Pixmap::new(n, n).unwrap();
        let scale = n as f32 / tree.size().width();
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut pix.as_mut(),
        );
        let png = pix.encode_png().unwrap();
        ico.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend((png.len() as u32).to_le_bytes());
        ico.extend(((6 + 16 * sizes.len() + images.len()) as u32).to_le_bytes());
        images.extend(png);
    }
    ico.extend(images);
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("app.ico");
    fs::write(&path, ico).unwrap();
    winresource::WindowsResource::new()
        .set_icon(path.to_str().unwrap())
        .set_manifest(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo>
</assembly>"#)
        .set("ProductName", "spacelibre ZIP")
        .set("FileDescription", "spacelibre ZIP")
        .compile()
        .unwrap();
}
#[cfg(not(windows))]
fn main() {}
