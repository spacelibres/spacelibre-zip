//! Rasterization shared by the Rust build script and pixel parity tests.
use resvg::{tiny_skia, usvg};

pub const MARK: &str = include_str!("../assets/icon-primary.svg");
pub const LOGO: &str = include_str!("../assets/horizontal-primary.svg");
pub const ART: &str = include_str!("../assets/archive.svg");

pub fn resolve(svg: &str, colors: &serde_json::Value) -> String {
    let color = |name: &str| colors[name].as_str().unwrap().to_ascii_lowercase();
    if svg.contains("data-color-mode=\"monochrome\"") {
        return svg.into();
    }
    svg.replace(
        "stroke=\"#002044\"",
        &format!("stroke=\"{}\"", color("planetOnLight")),
    )
    .replace("#007bff", &color("primaryOnLight"))
    .replace("#002044", &color("ink"))
    .replace("@ink", &color("ink"))
    .replace("@card", &color("card"))
    .replace("@surface", &color("surface"))
    .replace("@line", &color("line"))
    .replace("@primary", &color("primary"))
    .replace("@light", &color("primaryOnLight"))
    .replace("@secondary", &color("secondary"))
    .replace("@accent", &color("accent"))
    .replace("@planet", &color("planetOnLight"))
}

/// Reuse just the folder in the home illustration, without its background,
/// orbit or floating decorations. Keep the original rotation and proportions.
pub fn document_svg(colors: &serde_json::Value) -> String {
    let defs = ART
        .split_once("<defs>")
        .unwrap()
        .1
        .split_once("</defs>")
        .unwrap()
        .0;
    let folder = ART
        .split_once("<!-- folder:start -->")
        .unwrap()
        .1
        .split_once("<!-- folder:end -->")
        .unwrap()
        .0;
    resolve(
        &format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="270" height="270" viewBox="115 25 270 270"><defs>{defs}</defs>{folder}</svg>"#
        ),
        colors,
    )
}

pub fn raster(svg: &str, width: u32) -> tiny_skia::Pixmap {
    let tree = usvg::Tree::from_str(svg, &Default::default()).unwrap();
    let scale = width as f32 / tree.size().width();
    let mut pix =
        tiny_skia::Pixmap::new(width, (tree.size().height() * scale).round() as u32).unwrap();
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pix.as_mut(),
    );
    pix
}

pub fn pixels(image: &tiny_skia::Pixmap, icon: bool) -> Vec<u8> {
    if !icon {
        return image.data().to_vec();
    }
    image
        .pixels()
        .iter()
        .flat_map(|p| {
            let q = p.demultiply();
            [q.red(), q.green(), q.blue(), q.alpha()]
        })
        .collect()
}
