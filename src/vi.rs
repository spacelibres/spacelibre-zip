use eframe::egui::*;
use std::{fs, io::Read, sync::Arc};

type Asset = (u32, u32, &'static [u8]);
const IMAGES: &[[Asset; 3]] = include!(concat!(env!("OUT_DIR"), "/art.rs"));

fn decode((width, height, data): Asset) -> Vec<u8> {
    let mut pixels = vec![0; (width * height * 4) as usize];
    flate2::read::DeflateDecoder::new(data)
        .read_exact(&mut pixels)
        .unwrap();
    for i in 4..pixels.len() {
        pixels[i] = pixels[i].wrapping_add(pixels[i - 4]);
    }
    pixels
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub ink: Color32,
    pub card: Color32,
    pub muted: Color32,
    pub surface: Color32,
    pub line: Color32,
    pub main: Color32,
    pub primary: Color32,
    #[cfg(test)]
    pub planet: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub deep: Color32,
    images: &'static [Asset; 3],
}
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let v = |a: u8, b: u8| (a as f32 * (1. - t) + b as f32 * t).round() as u8;
    Color32::from_rgb(v(a.r(), b.r()), v(a.g(), b.g()), v(a.b(), b.b()))
}
#[cfg(test)]
fn hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

pub fn themes() -> Vec<Palette> {
    let presets: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("../assets/palette-tokens.json")).unwrap();
    presets
        .into_iter()
        .enumerate()
        .map(|(idx, preset)| {
            let color =
                |key: &str| Color32::from_hex(preset["colors"][key].as_str().unwrap()).unwrap();
            Palette {
                ink: color("ink"),
                card: color("card"),
                muted: mix(color("muted"), color("ink"), 0.25),
                surface: color("surface"),
                line: color("line"),
                main: color("primaryOnLight"),
                primary: color("primary"),
                #[cfg(test)]
                planet: color("planetOnLight"),
                success: color("success"),
                warning: color("warning"),
                danger: color("danger"),
                deep: color("deep"),
                images: &IMAGES[idx],
            }
        })
        .collect()
}

impl Palette {
    pub fn tint(self) -> Color32 {
        mix(self.card, self.primary, 0.11)
    }
    pub fn button(self) -> Color32 {
        mix(self.main, self.deep, 0.07)
    }
    pub fn icon(self) -> IconData {
        let asset = self.images[0];
        IconData {
            width: asset.0,
            height: asset.1,
            rgba: decode(asset),
        }
    }
    pub fn style(self, ctx: &Context) {
        ctx.set_theme(Theme::Light);
        let mut v = Visuals::light();
        v.override_text_color = Some(self.ink);
        v.window_fill = self.card;
        v.panel_fill = self.card;
        v.extreme_bg_color = self.surface;
        v.selection.bg_fill = self.tint();
        v.selection.stroke = Stroke::new(1., self.ink);
        v.hyperlink_color = self.button();
        v.widgets.inactive.weak_bg_fill = self.surface;
        v.widgets.hovered.weak_bg_fill = self.tint();
        v.widgets.active.weak_bg_fill = self.tint();
        v.widgets.inactive.bg_fill = self.surface;
        v.widgets.inactive.bg_stroke = Stroke::new(1., self.muted);
        v.widgets.hovered.bg_stroke = Stroke::new(1., self.main);
        v.widgets.active.bg_stroke = Stroke::new(1., self.main);
        v.text_edit_bg_color = Some(self.card);
        v.widgets.hovered.bg_fill = self.tint();
        v.widgets.active.bg_fill = self.tint();
        v.widgets.noninteractive.bg_stroke = Stroke::new(1., self.line);
        ctx.set_visuals(v);
        ctx.global_style_mut(|s| {
            s.spacing.button_padding = vec2(12., 7.);
            s.spacing.item_spacing = vec2(8., 8.);
            s.spacing.interact_size.y = 32.;
            for style in [TextStyle::Body, TextStyle::Button] {
                s.text_styles.insert(style, FontId::proportional(15.));
            }
        });
    }
}

pub struct Art {
    pub logo: TextureHandle,
    pub illustration: TextureHandle,
}
impl Art {
    pub fn new(ctx: &Context, c: Palette) -> Self {
        let load = |name: &str, asset: Asset| {
            ctx.load_texture(
                name,
                ColorImage::from_rgba_premultiplied(
                    [asset.0 as usize, asset.1 as usize],
                    &decode(asset),
                ),
                TextureOptions::LINEAR,
            )
        };
        Self {
            logo: load("spacelibre", c.images[1]),
            illustration: load("archive", c.images[2]),
        }
    }
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
// Keep a Windows read handle that denies writes for the entire lifetime of
// the mapped bytes. Only the fixed OS font paths below are eligible.
#[cfg(windows)]
struct SystemFont {
    view: memmap2::Mmap,
    _file: fs::File,
}
#[cfg(windows)]
impl AsRef<[u8]> for SystemFont {
    fn as_ref(&self) -> &[u8] {
        &self.view
    }
}
fn system_font(path: &str) -> Option<FontData> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ};
        if let Ok(file) = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
            .open(path)
        {
            // SAFETY: fixed system fonts only. The handle excludes concurrent writers,
            // stays open with the view and refers to the same file across replacement.
            if let Ok(view) = unsafe { memmap2::Mmap::map(&file) } {
                return Some(FontData::from_blob(
                    Arc::new(SystemFont { view, _file: file }),
                    0,
                ));
            }
        }
    }
    fs::read(path).ok().map(FontData::from_owned)
}

pub fn fonts(ctx: &Context, lang: crate::Lang) {
    let mut fonts = base_fonts();
    let normal = FontFamily::Proportional;
    let strong = bold(12.).family;
    let mono = FontFamily::Monospace;
    fonts
        .families
        .insert(strong.clone(), fonts.families[&normal].clone());
    let mut add = |family: &FontFamily, name: &str, paths: &[&str]| {
        if let Some(data) = paths.iter().find_map(|p| system_font(p)) {
            fonts.font_data.insert(name.into(), Arc::new(data));
            fonts
                .families
                .get_mut(family)
                .unwrap()
                .insert(0, name.into());
        }
    };
    add(
        &normal,
        "cjk",
        &[
            "C:/Windows/Fonts/msyh.ttc",
            "C:/Windows/Fonts/msjh.ttc",
            "C:/Windows/Fonts/YuGothR.ttc",
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
        ],
    );
    add(
        &strong,
        "cjk-bold",
        &[
            "C:/Windows/Fonts/msyhbd.ttc",
            "C:/Windows/Fonts/msjhbd.ttc",
            "C:/Windows/Fonts/YuGothB.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
        ],
    );
    add(
        &normal,
        "arial",
        &[
            "C:/Windows/Fonts/arial.ttf",
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf",
        ],
    );
    add(
        &strong,
        "arial-bold",
        &[
            "C:/Windows/Fonts/arialbd.ttf",
            "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
            "/usr/share/fonts/truetype/liberation2/LiberationSans-Bold.ttf",
        ],
    );
    add(
        &mono,
        "consolas",
        &[
            "C:/Windows/Fonts/consola.ttf",
            "/System/Library/Fonts/Menlo.ttc",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        ],
    );
    if fonts.font_data.contains_key("cjk") {
        if !fonts.font_data.contains_key("cjk-bold") {
            fonts.families.get_mut(&strong).unwrap().push("cjk".into());
        }
        fonts.families.get_mut(&mono).unwrap().push("cjk".into());
    }
    let families = [normal, strong, mono];
    add_fallbacks(&mut fonts, &families);
    // Keep spaces and letters together in one shaping run even without OS fonts.
    if lang.rtl() && !cfg!(windows) {
        let face = if matches!(lang.code(), "he" | "yi") {
            "NotoSansHebrew-Regular.ttf"
        } else {
            "NotoSansArabic-Regular.ttf"
        };
        for family in &families[..2] {
            let list = fonts.families.get_mut(family).unwrap();
            list.retain(|entry| entry != face);
            list.insert(0, face.into());
        }
    }
    ctx.set_fonts(fonts);
}

type PackedFont = (&'static str, usize, &'static [u8]);
const FONTS: &[PackedFont] = include!(concat!(env!("OUT_DIR"), "/fonts.rs"));

fn base_fonts() -> FontDefinitions {
    // Reuse the same decompressed faces when switching UI languages.
    static BASE: std::sync::OnceLock<FontDefinitions> = std::sync::OnceLock::new();
    BASE.get_or_init(|| {
        let mut fonts = FontDefinitions::empty();
        for &(name, len, bytes) in FONTS {
            let mut raw = vec![0; len];
            flate2::read::DeflateDecoder::new(bytes)
                .read_exact(&mut raw)
                .unwrap();
            let mut face = FontData::from_owned(raw);
            if name == "egui-icons" {
                face.tweak.scale = 0.90;
            }
            fonts.font_data.insert(name.into(), Arc::new(face));
        }
        fonts.families.insert(
            FontFamily::Proportional,
            vec!["Ubuntu-Light".into(), "egui-icons".into()],
        );
        fonts.families.insert(
            FontFamily::Monospace,
            vec!["Hack".into(), "Ubuntu-Light".into(), "egui-icons".into()],
        );
        fonts
    })
    .clone()
}

fn add_fallbacks(fonts: &mut FontDefinitions, families: &[FontFamily]) {
    for &(name, _, _) in &FONTS[3..] {
        for family in families {
            fonts.families.get_mut(family).unwrap().push(name.into());
        }
    }
}

#[test]
fn bundled_fonts_cover_translations() {
    use crate::i18n::{Key, Lang};
    let ctx = Context::default();
    let mut fonts = base_fonts();
    add_fallbacks(&mut fonts, &[FontFamily::Proportional]);
    ctx.set_fonts(fonts);
    let _ = ctx.run_ui(Default::default(), |ui| {
        ui.fonts_mut(|fonts| {
            let mut missing = std::collections::BTreeSet::new();
            let font = FontId::proportional(16.);
            for &lang in Lang::ALL {
                let extra = crate::usb::Text::new(lang);
                for text in Key::ALL
                    .iter()
                    .map(|&k| lang.t(k))
                    .chain(lang.model_labels())
                    .chain([lang.shell_labels()[0]])
                    .chain(extra.all())
                {
                    for c in text
                        .chars()
                        .filter(|c| !c.is_whitespace() && !matches!(*c, '\u{200c}' | '\u{200d}'))
                    {
                        if !fonts.has_glyph(&font, c) {
                            missing.insert(c);
                        }
                    }
                }
            }
            assert!(missing.is_empty(), "{missing:?}");
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artwork::*;
    fn luminance(c: Color32) -> f32 {
        let f = |v: u8| {
            let t = v as f32 / 255.;
            if t <= 0.04045 {
                t / 12.92
            } else {
                ((t + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    }
    #[test]
    fn archive_file_artwork() {
        let svg = include_str!(concat!(env!("OUT_DIR"), "/document.svg"));
        let palettes: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../assets/palette-tokens.json")).unwrap();
        assert_eq!(document_svg(&palettes[0]["colors"]), svg);
        assert!(!svg.contains('@'));
        assert!(svg.contains("skewX(-3.6)"));
        assert!(!svg.contains("<ellipse"));
        for width in [16, 24, 32, 48, 64, 128, 256, 512] {
            let image = raster(svg, width);
            assert_eq!(image.height(), width);
            assert!(
                image.pixels().iter().filter(|p| p.alpha() > 128).count()
                    > (width * width / 2) as usize
            );
            for i in 0..width {
                for (x, y) in [(0, i), (width - 1, i), (i, 0), (i, width - 1)] {
                    if width >= 128 {
                        assert_eq!(
                            image.pixel(x, y).unwrap().alpha(),
                            0,
                            "clipped at {width} px"
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn masters_and_contrast() {
        assert_eq!(themes().len(), 6);
        let palettes: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../assets/palette-tokens.json")).unwrap();
        assert_eq!(IMAGES.len(), palettes.len());
        for (c, palette) in themes().into_iter().zip(palettes) {
            let colors = &palette["colors"];
            for ((svg, width), asset) in [(MARK, 128), (LOGO, 810), (ART, 1020)]
                .into_iter()
                .zip(*c.images)
            {
                let image = raster(&resolve(svg, colors), width);
                assert_eq!((image.width(), image.height()), (asset.0, asset.1));
                assert!(pixels(&image, width == 128) == decode(asset));
            }
            for color in [c.ink, c.muted, c.button(), c.danger, c.success, c.warning] {
                assert!(
                    (luminance(c.card) + 0.05) / (luminance(color) + 0.05) >= 4.5,
                    "{}",
                    hex(color)
                );
            }
            for svg in [LOGO, MARK] {
                let rendered = resolve(svg, colors);
                assert!(rendered.contains(&hex(c.planet)) && rendered.contains(&hex(c.main)));
                assert!(rendered.contains("fill=\"black\""));
                for width in [16, 24, 32, 240] {
                    let img = raster(&rendered, width);
                    assert!(img.pixels().iter().any(|p| p.alpha() > 0));
                }
            }
            assert!(!resolve(ART, colors).contains('@'));
        }
    }
}
