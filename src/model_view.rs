//! A bounded, offline, orthographic geometry view. The depth buffer is
//! transient. An idle model retains only the uploaded texture and mesh.
use crate::{archive::glb::Mesh, vi::Palette};
use eframe::egui::*;

pub struct Viewer {
    files: bool,
    angle: Vec2,
    zoom: f32,
    image: Option<(TextureHandle, Color32)>,
}
impl Default for Viewer {
    fn default() -> Self {
        Self {
            files: false,
            angle: vec2(-0.58, 0.28),
            zoom: 1.,
            image: None,
        }
    }
}
impl Viewer {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        c: Palette,
        mesh: Option<&Mesh>,
        labels: [&str; 4],
    ) -> bool {
        use crate::ui::{Icon, action, area, label};
        let [hint, preview, files, unavailable] = labels;
        let Some(mesh) = mesh else {
            label(
                ui,
                area(r.left(), r.top(), r.width(), 36.),
                unavailable,
                FontId::proportional(15.),
                c.muted,
            );
            return false;
        };
        let p = ui.painter().clone();
        let button = area(r.right() - 186., r.top(), 186., 38.);
        if action(
            ui,
            c,
            button,
            if self.files { Icon::File } else { Icon::Folder },
            if self.files { preview } else { files },
            false,
        ) {
            self.files = !self.files;
        }
        let info = area(r.left(), r.top(), r.width() - 198., 38.);
        let msg = if self.files { preview } else { hint };
        label(ui, info, msg, FontId::proportional(15.), c.muted);
        ui.interact(info, ui.scope_id().with("model-info"), Sense::hover())
            .on_hover_text(msg);
        if self.files {
            return false;
        }
        let frame = Rect::from_min_max(r.min + vec2(0., 48.), r.max);
        p.rect_filled(frame, 12., c.tint());
        let resp = ui
            .interact(frame, ui.scope_id().with("3d"), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::Grab);
        let old = (self.angle, self.zoom);
        if resp.dragged() {
            self.angle += resp.drag_delta() * 0.01;
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }
        if resp.hovered() {
            self.zoom =
                (self.zoom * ui.input(|i| (i.smooth_scroll_delta.y * 0.003).exp())).clamp(0.15, 8.);
        }
        if resp.double_clicked() {
            self.angle = Self::default().angle;
            self.zoom = 1.
        }
        let pixels = ui.ctx().pixels_per_point();
        let size = frame.size() * pixels.min(1200. / frame.width()).min(900. / frame.height());
        let dims = [size.x.max(1.) as usize, size.y.max(1.) as usize];
        if old != (self.angle, self.zoom)
            || self
                .image
                .as_ref()
                .is_none_or(|(tex, base)| tex.size() != dims || *base != c.main)
        {
            let Some(image) = render(mesh, dims, self.angle, self.zoom, c) else {
                *self = Self::default();
                self.files = true;
                ui.ctx().request_repaint();
                return false;
            };
            self.image = Some((
                ui.ctx().load_texture("mesh", image, TextureOptions::LINEAR),
                c.main,
            ));
        }
        crate::ui::image(ui, &self.image.as_ref().unwrap().0, frame);
        let stats = format!("△ {}   ·   {:.0}%", mesh.faces.len(), self.zoom * 100.);
        let strip = area(frame.left() + 10., frame.bottom() - 38., 185., 30.);
        p.rect_filled(strip, 6., c.card);
        label(
            ui,
            strip.shrink2(vec2(9., 0.)),
            stats,
            FontId::monospace(14.),
            c.ink,
        );
        true
    }
}

fn render(
    mesh: &Mesh,
    dims: [usize; 2],
    angles: Vec2,
    zoom: f32,
    c: Palette,
) -> Option<ColorImage> {
    let [w, h] = dims;
    let mut image = ColorImage::filled(dims, Color32::TRANSPARENT);
    let mut depth = vec![f32::NEG_INFINITY; w * h];
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for v in &mesh.points {
        for i in 0..3 {
            lo[i] = lo[i].min(v[i]);
            hi[i] = hi[i].max(v[i]);
        }
    }
    let center: [f32; 3] = std::array::from_fn(|i| (lo[i] + hi[i]) * 0.5);
    let (sy, cy) = angles.x.sin_cos();
    let (sx, cx) = angles.y.sin_cos();
    let mut verts: Vec<_> = mesh
        .points
        .iter()
        .map(|v| {
            let [x, y, z] = std::array::from_fn(|i| v[i] - center[i]);
            let (x, z) = (cy * x + sy * z, cy * z - sy * x);
            [x, sx * z - cx * y, cx * z + sx * y]
        })
        .collect();
    let radius = verts
        .iter()
        .map(|[x, y, z]| x * x + y * y + z * z)
        .fold(0., f32::max)
        .sqrt();
    if radius <= 0. {
        return None;
    }
    let scale = w.min(h) as f32 * 0.447 * zoom / radius;
    for [x, y, z] in &mut verts {
        *x = *x * scale + w as f32 * 0.5;
        *y = *y * scale + h as f32 * 0.5;
        *z *= scale;
    }
    let mut budget = 48_000_000usize;
    for &[ia, ib, ic] in &mesh.faces {
        let ([x, y, z], [u, v, q], [a, b, d]) =
            (verts[ia as usize], verts[ib as usize], verts[ic as usize]);
        let (dx, dy, dz, ex, ey, ez) = (u - x, v - y, q - z, a - x, b - y, d - z);
        let (nx, ny, nz) = (dy * ez - dz * ey, dz * ex - dx * ez, dx * ey - dy * ex);
        if nz.abs() < 1e-5 {
            continue;
        }
        let light = ((-0.38 * nx - 0.68 * ny + 0.625 * nz) * nz.signum()
            / (nx * nx + ny * ny + nz * nz).sqrt())
        .clamp(0., 1.);
        let mix = |i: usize| {
            let dark = c.deep[i] as f32;
            let mid = c.main[i] as f32;
            let pale = c.tint()[i] as f32;
            if light < 0.45 {
                (dark + (mid - dark) * light / 0.45) as u8
            } else {
                (mid + (pale - mid) * (light - 0.45) * 1.38) as u8
            }
        };
        let color = Color32::from_rgb(mix(0), mix(1), mix(2));
        let left = (x.min(u).min(a) as usize).min(w);
        let right = (x.max(u).max(a).ceil() as usize).min(w);
        let top = (y.min(v).min(b) as usize).min(h);
        let bottom = (y.max(v).max(b).ceil() as usize).min(h);
        budget = budget.checked_sub((right - left) * (bottom - top))?;
        if left == right {
            continue;
        }
        for row in top..bottom {
            let py = row as f32 + 0.5 - y;
            for col in left..right {
                let px = col as f32 + 0.5 - x;
                let s = (px * ey - py * ex) / nz;
                let t = (py * dx - px * dy) / nz;
                if s >= -1e-5 && t >= -1e-5 && s + t <= 1.00001 {
                    let i = row * w + col;
                    let value = z + s * dz + t * ez;
                    if value > depth[i] {
                        depth[i] = value;
                        image.pixels[i] = color
                    }
                }
            }
        }
    }
    Some(image)
}
#[test]
fn rotation_changes_visible_geometry() {
    let mesh = Mesh {
        points: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
        faces: vec![[0, 1, 2]],
    };
    let draw = |yaw| render(&mesh, [96, 96], vec2(yaw, 0.), 1., crate::vi::themes()[0]).unwrap();
    let flat = draw(0.);
    assert!(flat.pixels.iter().filter(|c| c.a() != 0).count() > 1000);
    assert_ne!(flat.pixels, draw(0.7).pixels);
}
