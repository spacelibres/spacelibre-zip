use eframe::egui::*;
use resvg::{tiny_skia, usvg};
use std::{fs, sync::Arc};

const MARK: &str = include_str!("../assets/icon-primary.svg");
const LOGO: &str = include_str!("../assets/horizontal-primary.svg");
const ART: &str = include_str!("../assets/archive.svg");

#[derive(Clone, Copy)]
pub struct Palette {
    pub ink: Color32,
    pub card: Color32,
    pub muted: Color32,
    pub surface: Color32,
    pub line: Color32,
    pub main: Color32,
    pub primary: Color32,
    pub planet: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub deep: Color32,
    secondary: Color32,
    accent: Color32,
}
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let v = |a: u8, b: u8| (a as f32 * (1. - t) + b as f32 * t).round() as u8;
    Color32::from_rgb(v(a.r(), b.r()), v(a.g(), b.g()), v(a.b(), b.b()))
}
fn hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

pub fn themes() -> Vec<Palette> {
    let presets: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("../assets/palette-tokens.json")).unwrap();
    presets
        .into_iter()
        .map(|preset| {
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
                planet: color("planetOnLight"),
                success: color("success"),
                warning: color("warning"),
                danger: color("danger"),
                deep: color("deep"),
                secondary: color("secondary"),
                accent: color("accent"),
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
    fn resolve(self, svg: &str) -> String {
        if svg.contains("data-color-mode=\"monochrome\"") {
            return svg.into();
        }
        svg.replace(
            "stroke=\"#002044\"",
            &format!("stroke=\"{}\"", hex(self.planet)),
        )
        .replace("#007bff", &hex(self.main))
        .replace("#002044", &hex(self.ink))
        .replace("@ink", &hex(self.ink))
        .replace("@card", &hex(self.card))
        .replace("@surface", &hex(self.surface))
        .replace("@line", &hex(self.line))
        .replace("@primary", &hex(self.primary))
        .replace("@light", &hex(self.main))
        .replace("@secondary", &hex(self.secondary))
        .replace("@accent", &hex(self.accent))
        .replace("@planet", &hex(self.planet))
    }
    pub fn icon(self) -> IconData {
        let img = raster(&self.resolve(MARK), 128);
        IconData {
            width: img.width(),
            height: img.height(),
            rgba: img
                .pixels()
                .iter()
                .flat_map(|p| {
                    let q = p.demultiply();
                    [q.red(), q.green(), q.blue(), q.alpha()]
                })
                .collect(),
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

fn raster(svg: &str, width: u32) -> tiny_skia::Pixmap {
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
pub struct Art {
    pub logo: TextureHandle,
    pub illustration: TextureHandle,
}
impl Art {
    pub fn new(ctx: &Context, c: Palette) -> Self {
        let load = |name: &str, svg: &str, w| {
            let img = raster(&c.resolve(svg), w);
            ctx.load_texture(
                name,
                ColorImage::from_rgba_premultiplied(
                    [w as usize, img.height() as usize],
                    img.data(),
                ),
                TextureOptions::LINEAR,
            )
        };
        Self {
            logo: load("spacelibre", LOGO, 810),
            illustration: load("archive", ART, 1020),
        }
    }
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn fonts(ctx: &Context, lang: crate::Lang) {
    let mut fonts = FontDefinitions::default();
    let normal = FontFamily::Proportional;
    let strong = bold(12.).family;
    let mono = FontFamily::Monospace;
    fonts
        .families
        .insert(strong.clone(), fonts.families[&normal].clone());
    let mut add = |family: &FontFamily, name: &str, paths: &[&str]| {
        if let Some(data) = paths.iter().find_map(|p| fs::read(p).ok()) {
            fonts
                .font_data
                .insert(name.into(), Arc::new(FontData::from_owned(data)));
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
        let face = if lang == crate::Lang::He {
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

fn add_fallbacks(fonts: &mut FontDefinitions, families: &[FontFamily]) {
    let faces: &[(&str, &'static [u8])] = &[
        (
            "NotoSans-Regular.ttf",
            include_bytes!("../assets/fonts/NotoSans-Regular.ttf"),
        ),
        (
            "NotoSansArabic-Regular.ttf",
            include_bytes!("../assets/fonts/NotoSansArabic-Regular.ttf"),
        ),
        (
            "NotoSansBengali-Regular.ttf",
            include_bytes!("../assets/fonts/NotoSansBengali-Regular.ttf"),
        ),
        (
            "NotoSansDevanagari-Regular.ttf",
            include_bytes!("../assets/fonts/NotoSansDevanagari-Regular.ttf"),
        ),
        (
            "NotoSansHebrew-Regular.ttf",
            include_bytes!("../assets/fonts/NotoSansHebrew-Regular.ttf"),
        ),
        (
            "NotoSansThai-Regular.ttf",
            include_bytes!("../assets/fonts/NotoSansThai-Regular.ttf"),
        ),
        (
            "NotoSansCJKsc-Regular.otf",
            include_bytes!("../assets/fonts/NotoSansCJKsc-Regular.otf"),
        ),
    ];
    for &(name, bytes) in faces {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
        for family in families {
            fonts.families.get_mut(family).unwrap().push(name.into());
        }
    }
}

#[test]
fn bundled_fonts_cover_translations() {
    use crate::i18n::{Key, Lang};
    let ctx = Context::default();
    let mut fonts = FontDefinitions::default();
    add_fallbacks(&mut fonts, &[FontFamily::Proportional]);
    ctx.set_fonts(fonts);
    let _ =
        ctx.run_ui(Default::default(), |ui| {
            ui.fonts_mut(|fonts| {
                let mut missing = std::collections::BTreeSet::new();
                let font = FontId::proportional(16.);
                for &lang in Lang::ALL {
                    for &key in Key::ALL {
                        for c in lang.t(key).chars().filter(|c| {
                            !c.is_whitespace() && !matches!(*c, '\u{200c}' | '\u{200d}')
                        }) {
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
    fn masters_and_contrast() {
        assert_eq!(themes().len(), 6);
        for c in themes() {
            for color in [c.ink, c.muted, c.button(), c.danger, c.success, c.warning] {
                assert!(
                    (luminance(c.card) + 0.05) / (luminance(color) + 0.05) >= 4.5,
                    "{}",
                    hex(color)
                );
            }
            for svg in [LOGO, MARK] {
                let rendered = c.resolve(svg);
                assert!(rendered.contains(&hex(c.planet)) && rendered.contains(&hex(c.main)));
                assert!(rendered.contains("fill=\"black\""));
                for width in [16, 24, 32, 240] {
                    let img = raster(&rendered, width);
                    assert!(img.pixels().iter().any(|p| p.alpha() > 0));
                }
            }
            assert!(!c.resolve(ART).contains('@'));
        }
    }
}
