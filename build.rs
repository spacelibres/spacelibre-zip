#[path = "src/artwork.rs"]
mod artwork;

fn main() {
    use artwork::*;
    use flate2::{Compression, write::DeflateEncoder};
    use std::{env, fs, io::Write, path::PathBuf};
    for file in [
        "build.rs",
        "src/artwork.rs",
        "assets/palette-tokens.json",
        "assets/icon-primary.svg",
        "assets/horizontal-primary.svg",
        "assets/archive.svg",
        "assets/fonts",
        "src/locales/global.tsv",
        "src/i18n.rs",
    ] {
        println!("cargo:rerun-if-changed={file}");
    }

    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    // One deflate stream per added language. The menu can read names without
    // decompressing all translations. Preserve enum names in saved settings.
    let raw = fs::read_to_string("src/locales/global.tsv").unwrap();
    let mut rows = raw.lines();
    let header = rows.next().unwrap().split('\t').collect::<Vec<_>>();
    let source = fs::read_to_string("src/i18n.rs").unwrap();
    let keys: Vec<_> = source
        .split_once("strings! {")
        .unwrap()
        .1
        .split_once("\n}")
        .unwrap()
        .0
        .lines()
        .filter_map(|s| s.trim().split_once(':').map(|x| x.0))
        .collect();
    assert_eq!(keys, &header[1..header.len() - 8], "translation key order");
    let name_column = header.iter().position(|s| *s == "Language").unwrap();
    let mut global = String::from("global_languages! { key;\n");
    for line in rows {
        let fields = line.split('\t').collect::<Vec<_>>();
        let code = fields[0];
        assert!(code.chars().all(|c| c.is_ascii_alphabetic() || c == '-'));
        assert_eq!(fields.len(), header.len(), "{code}");
        assert!(fields.iter().all(|s| !s.trim().is_empty()));
        let name = fields[name_column];
        let mut stream = DeflateEncoder::new(Vec::new(), Compression::best());
        stream
            .write_all(line.split_once('\t').unwrap().1.as_bytes())
            .unwrap();
        fs::write(
            out.join(format!("{code}.deflate")),
            stream.finish().unwrap(),
        )
        .unwrap();
        global.push_str(&format!(
            "Locale{} => ({code:?},{name:?}),\n",
            code.replace('-', "").to_ascii_uppercase()
        ));
    }
    global.push('}');
    fs::write(out.join("languages.rs"), global).unwrap();
    // Pack exactly the same built-in typefaces as epaint's default_fonts,
    // plus the multilingual fallback set. Never depend on external downloads.
    use epaint_default_fonts::{EGUI_ICONS, HACK_REGULAR, UBUNTU_LIGHT};
    let mut fonts = String::from("&[\n");
    let mut pack = |name: &str, bytes: &[u8]| {
        let mut zip = DeflateEncoder::new(Vec::new(), Compression::best());
        zip.write_all(bytes).unwrap();
        let data = zip.finish().unwrap();
        let mut check = Vec::new();
        std::io::Read::read_to_end(
            &mut flate2::read::DeflateDecoder::new(&data[..]),
            &mut check,
        )
        .unwrap();
        assert!(bytes == check);
        let file = format!("{name}.deflate");
        fs::write(out.join(&file), data).unwrap();
        fonts.push_str(&format!(
            "(\"{name}\", {}, include_bytes!(\"{file}\")),\n",
            bytes.len()
        ));
    };
    pack("Hack", HACK_REGULAR);
    pack("Ubuntu-Light", UBUNTU_LIGHT);
    pack("egui-icons", EGUI_ICONS);
    for name in [
        "NotoSans-Regular.ttf",
        "NotoSansArabic-Regular.ttf",
        "NotoSansBengali-Regular.ttf",
        "NotoSansDevanagari-Regular.ttf",
        "NotoSansHebrew-Regular.ttf",
        "NotoSansThai-Regular.ttf",
        "CJK-UI.otf",
        "NotoSansArmenian-Regular.ttf",
        "NotoSansEthiopic-Regular.ttf",
        "NotoSansGeorgian-Regular.ttf",
        "NotoSansGujarati-Regular.ttf",
        "NotoSansGurmukhi-Regular.ttf",
        "NotoSansKannada-Regular.ttf",
        "NotoSansKhmer-Regular.ttf",
        "NotoSansLao-Regular.ttf",
        "NotoSansMalayalam-Regular.ttf",
        "NotoSansMyanmar-Regular.ttf",
        "NotoSansOriya-Regular.ttf",
        "NotoSansSinhala-Regular.ttf",
        "NotoSansTamil-Regular.ttf",
        "NotoSansTelugu-Regular.ttf",
    ] {
        pack(name, &fs::read(format!("assets/fonts/{name}")).unwrap());
    }
    fonts.push(']');
    fs::write(out.join("fonts.rs"), fonts).unwrap();
    let palettes: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("assets/palette-tokens.json")).unwrap();
    let mut table = String::from("&[\n");
    for (idx, palette) in palettes.iter().enumerate() {
        table.push_str("[\n");
        for (name, svg, width) in [("icon", MARK, 128), ("logo", LOGO, 810), ("art", ART, 1020)] {
            let image = raster(&resolve(svg, &palette["colors"]), width);
            let mut bytes = pixels(&image, name == "icon");
            // Subtract the previous pixel to pack gradients without changing any RGBA values.
            for i in (4..bytes.len()).rev() {
                bytes[i] = bytes[i].wrapping_sub(bytes[i - 4]);
            }
            let mut zip = DeflateEncoder::new(Vec::new(), Compression::best());
            zip.write_all(&bytes).unwrap();
            let file = format!("{name}-{idx}.deflate");
            fs::write(out.join(&file), zip.finish().unwrap()).unwrap();
            table.push_str(&format!(
                "({}, {}, include_bytes!(\"{}\")),\n",
                width,
                image.height(),
                file
            ));
        }
        table.push_str("],\n");
    }
    table.push(']');
    fs::write(out.join("art.rs"), table).unwrap();
    let palettes: serde_json::Value =
        serde_json::from_str(include_str!("assets/palette-tokens.json")).unwrap();
    let svg = resolve(MARK, &palettes[0]["colors"]);
    fs::write(out.join("desktop.svg"), &svg).unwrap();
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        let mut icns = b"icns\0\0\0\0".to_vec();
        for (tag, width) in [
            (b"icp4", 16),
            (b"icp5", 32),
            (b"icp6", 64),
            (b"ic07", 128),
            (b"ic08", 256),
            (b"ic09", 512),
        ] {
            let png = raster(&svg, width).encode_png().unwrap();
            icns.extend_from_slice(tag);
            icns.extend_from_slice(&(png.len() as u32 + 8).to_be_bytes());
            icns.extend_from_slice(&png);
        }
        let size = icns.len() as u32;
        icns[4..8].copy_from_slice(&size.to_be_bytes());
        fs::write(out.join("desktop.icns"), icns).unwrap();
    }
    #[cfg(windows)]
    windows_icon();
}

// Embed the official mark in Explorer as well as the live window.
#[cfg(windows)]
fn windows_icon() {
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
