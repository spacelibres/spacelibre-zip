use super::*;
use std::collections::BTreeSet;

fn types() -> (BTreeSet<String>, String) {
    let mut known = BTreeSet::new();
    let mut icons = BTreeSet::<String>::new();
    let mut xml = String::from(
        "<?xml version=\"1.0\"?>\n<mime-info xmlns=\"http://www.freedesktop.org/standards/shared-mime-info\">\n",
    );
    let mut patterns = std::collections::BTreeMap::<String, Vec<String>>::new();
    // Match literal extension globs only. Never offer a catch-all handler.
    for path in ["/usr/local/share/mime/globs2", "/usr/share/mime/globs2"] {
        let db = fs::read_to_string(path).unwrap_or_default();
        for line in db.lines() {
            let mut fields = line.split(':');
            let (Some(weight), Some(mime), Some(glob)) =
                (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            if weight.parse::<u32>().is_err()
                || !mime.starts_with("application/") && !mime.starts_with("model/")
                || matches!(
                    mime,
                    "application/octet-stream"
                        | "application/x-executable"
                        | "application/x-sharedlib"
                )
                || !mime
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"/.-_+".contains(&c))
            {
                continue;
            }
            if let Some(ext) = glob.strip_prefix("*.") {
                patterns
                    .entry(ext.to_ascii_lowercase())
                    .or_default()
                    .push(mime.to_owned());
            }
        }
    }
    let canonical: BTreeSet<_> = spacelibre_zip::archive::FORMATS
        .iter()
        .map(|f| f.suffix.to_ascii_lowercase())
        .collect();
    for suffix in spacelibre_zip::archive::extensions() {
        let ext = suffix.to_ascii_lowercase();
        if let Some(names) = patterns.get(&ext) {
            // Linux icons are shared per MIME type, not per selected handler.
            // Don't override unrelated document/editor icons (e.g. DOCX aliases).
            if canonical.contains(&ext) && names.len() == 1 {
                icons.insert(names[0].clone());
            }
            known.extend(names.iter().cloned());
        } else {
            let mime = match ext.as_str() {
                "zip" => "application/zip".to_owned(),
                "rar" => "application/vnd.rar".to_owned(),
                "iso" => "application/x-cd-image".to_owned(),
                "7z" => "application/x-7z-compressed".to_owned(),
                "glb" => "model/gltf-binary".to_owned(),
                _ => format!("application/x-spacelibre-zip-{ext}"),
            };
            xml.push_str(&format!("<mime-type type=\"{mime}\"><comment>SpaceLibre ZIP · {ext}</comment><icon name=\"spacelibre-zip-archive\"/><glob weight=\"30\" pattern=\"*.{ext}\"/></mime-type>\n"));
            known.insert(mime);
        }
    }
    for mime in icons {
        xml.push_str(&format!(
            "<mime-type type=\"{mime}\"><icon name=\"spacelibre-zip-archive\"/></mime-type>\n"
        ));
    }
    known.insert("application/x-cd-image".into());
    xml.push_str("</mime-info>\n");
    (known, xml)
}

pub(super) fn install(data: &Path) -> io::Result<String> {
    let (known, xml) = types();
    let icon = data.join("icons/hicolor/scalable/apps/spacelibre-zip.svg");
    let mime = data.join("mime");
    fs::create_dir_all(icon.parent().unwrap())?;
    fs::write(
        icon,
        include_bytes!(concat!(env!("OUT_DIR"), "/desktop.svg")),
    )?;
    let files = data.join("icons/hicolor/scalable/mimetypes");
    fs::create_dir_all(&files)?;
    fs::write(
        files.join("spacelibre-zip-archive.svg"),
        include_bytes!(concat!(env!("OUT_DIR"), "/document.svg")),
    )?;
    fs::create_dir_all(mime.join("packages"))?;
    fs::write(mime.join("packages/spacelibre-zip.xml"), xml)?;
    let _ = Command::new("/usr/bin/update-mime-database")
        .arg(mime)
        .status();
    Ok(known.into_iter().collect::<Vec<_>>().join(";"))
}

#[allow(dead_code)] // Called only by interactive Setup.
pub(crate) fn set_defaults() -> io::Result<()> {
    let status = Command::new("/usr/bin/xdg-mime")
        .args(["default", "spacelibre-zip.desktop"])
        .args(types().0)
        .status()?;
    if !status.success() {
        return Err(io::Error::other("xdg-mime default"));
    }
    Ok(())
}

#[test]
fn mime_registration_is_specific() {
    let (names, xml) = types();
    assert!(names.contains("application/zip"));
    assert!(names.contains("application/x-cd-image"));
    assert!(!names.contains("application/octet-stream"));
    assert!(!names.contains("application/x-executable"));
    assert!(names.len() >= 100);
    let doc = roxmltree::Document::parse(&xml).unwrap();
    let mut icons = doc
        .descendants()
        .filter(|node| node.has_tag_name("icon"))
        .peekable();
    assert!(icons.peek().is_some());
    assert!(icons.all(|node| node.attribute("name") == Some("spacelibre-zip-archive")));
}
