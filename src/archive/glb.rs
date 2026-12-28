//! GLB 2.0 is a container. Extract its original resources even if the optional
//! geometry importer cannot interpret a particular extension. Never use asset
//! names as paths or resolve URIs via a filesystem or network provider.
use super::{extended::Mode, *};
use baozi_core::TopologyKind;
use baozi_import::{FormatRegistry, ImportLimits, Importer};
use serde_json::Value;
use std::io::Seek;

#[derive(Debug)]
pub struct Mesh {
    pub points: Vec<[f32; 3]>,
    pub faces: Vec<[u32; 3]>,
}
const MAX_BYTES: usize = 128 << 20;
const MAX_FACES: usize = 500_000;
const MAX_VERTICES: usize = 750_000;

fn geometry(bytes: &[u8], p: &Progress, meshopt: bool) -> Result<Mesh> {
    let mut registry = FormatRegistry::new();
    registry
        .register(baozi_format_gltf::GltfImporter::with_default_draco(
            |limits| std::sync::Arc::new(baozi_draco::DracoMeshDecoder::for_import(*limits)),
        ))
        .map_err(|_| Error::Unsupported)?;
    let mut limits = ImportLimits::default();
    limits.max_file_bytes = MAX_BYTES as u64;
    limits.max_total_bytes = 256 << 20;
    limits.max_image_bytes = 96 << 20;
    limits.max_vertices = MAX_VERTICES;
    limits.max_indices = MAX_FACES * 3;
    limits.max_meshes = 4096;
    limits.max_depth = 64;
    limits.max_nodes = 16384;
    limits.max_files = 256;
    let mut importer = Importer::new(registry).with_limits(limits);
    if meshopt {
        // Exponential filtering quantizes positions. Keep structural checks and
        // bound relative extrema rounding differences to one part in 10,000.
        use baozi_format_gltf::{GltfOptions, GltfStrictTolerances};
        importer = importer
            .with_mode(baozi_import::ImportMode::Strict)
            .with_option(GltfOptions::default().with_strict_tolerances(
                GltfStrictTolerances::khronos_validator().with_f32_extrema_relative_tolerance(1e-4),
            ));
    }
    let scene = importer
        .read_bytes("asset.glb", bytes)
        .map_err(|_| Error::Unsupported)?
        .scene;
    let worlds = scene.compute_world_transforms();
    let mut points = Vec::new();
    let mut faces = Vec::new();
    for (k, placement) in scene.placements(&worlds).enumerate() {
        p.check()?;
        if k >= 16384 {
            return Err(Error::Limit);
        }
        for part in &scene[placement.mesh].primitives {
            let n = part.positions.len();
            let start = points.len();
            if start + n > MAX_VERTICES {
                return Err(Error::Limit);
            }
            for i in 0..n {
                let v = placement
                    .transform
                    .transform_point3_f64(part.positions.get_f64(i))
                    .map(|v| v as f32);
                if !v.iter().all(|v| v.is_finite() && v.abs() < 1e15) {
                    return Err(Error::Changed);
                }
                points.push(v);
            }
            let count = part.indices.as_ref().map_or(n, Vec::len);
            let at = |i: usize| part.indices.as_ref().map_or(i as u32, |ind| ind[i]);
            let mut push = |a, b, c| -> Result<()> {
                if faces.len() >= MAX_FACES {
                    return Err(Error::Limit);
                }
                let tri = [at(a), at(b), at(c)];
                if tri.iter().any(|i| *i as usize >= n) {
                    return Err(Error::Changed);
                }
                faces.push(tri.map(|x| x + start as u32));
                Ok(())
            };
            match part.topology {
                TopologyKind::Triangles if count.is_multiple_of(3) => {
                    for i in (0..count).step_by(3) {
                        push(i, i + 1, i + 2)?;
                    }
                }
                TopologyKind::TriangleFan => {
                    for i in 2..count {
                        push(0, i - 1, i)?;
                    }
                }
                TopologyKind::TriangleStrip => {
                    for i in 2..count {
                        if i % 2 == 0 {
                            push(i - 2, i - 1, i)?;
                        } else {
                            push(i - 1, i - 2, i)?;
                        }
                    }
                }
                _ => return Err(Error::Unsupported),
            }
        }
    }
    if faces.is_empty() {
        return Err(Error::Unsupported);
    }
    Ok(Mesh { points, faces })
}
fn word(b: &[u8], offset: usize) -> Result<usize> {
    Ok(u32::from_le_bytes(
        b.get(offset..offset + 4)
            .ok_or(Error::Changed)?
            .try_into()
            .unwrap(),
    ) as usize)
}
fn number(v: &Value) -> Result<usize> {
    v.as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or(Error::Changed)
}
fn view<'a>(doc: &Value, ix: &Value, bin: &'a [u8]) -> Result<Option<&'a [u8]>> {
    let v = &doc["bufferViews"][number(ix)?];
    if number(&v["buffer"])? != 0 || !doc["buffers"][0]["uri"].is_null() {
        return Ok(None);
    }
    let start = v
        .get("byteOffset")
        .map(number)
        .transpose()?
        .unwrap_or_default();
    let end = start
        .checked_add(number(&v["byteLength"])?)
        .ok_or(Error::Limit)?;
    Ok(Some(bin.get(start..end).ok_or(Error::Changed)?))
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
pub(super) fn visit(mut file: File, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    if file.metadata()?.len() > MAX_BYTES as u64 {
        return Err(Error::Limit);
    }
    file.rewind()?;
    let mut data = Vec::new();
    file.take(MAX_BYTES as u64 + 1).read_to_end(&mut data)?;
    if data.get(..4) != Some(b"glTF") || word(&data, 4)? != 2 {
        return Err(Error::Unsupported);
    }
    if word(&data, 8)? != data.len() || data.len() > MAX_BYTES {
        return Err(Error::Changed);
    }
    let mut chunks = 0;
    let mut pos = 12;
    let mut bin = None;
    let mut json = None;
    let mut bytes = 0;
    let mut emit = |name: String, mut b: &[u8]| -> Result<()> {
        p.check()?;
        bytes += b.len() as u64;
        if bytes > 384 << 20 {
            return Err(Error::Limit);
        }
        let e = Entry {
            name,
            dir: false,
            size: b.len() as u64,
            packed: None,
            encrypted: false,
        };
        mode.entry(e, &mut b)
    };
    while pos < data.len() {
        let size = word(&data, pos)?;
        let kind = word(&data, pos + 4)?;
        pos += 8;
        if !size.is_multiple_of(4) || size > data.len() - pos || chunks >= 256 {
            return Err(Error::Changed);
        }
        let b = &data[pos..pos + size];
        match (chunks, kind) {
            (0, 0x4e4f534a) if size <= 4 << 20 => json = Some(b),
            (1, 0x004e4942) => bin = Some(b),
            (0, _) | (_, 0x004e4942 | 0x4e4f534a) => return Err(Error::Changed),
            _ => emit(format!("chunks/{chunks}-{kind:08x}.bin"), b)?,
        }
        chunks += 1;
        pos += size;
    }
    let raw = json.ok_or(Error::Changed)?;
    let mut doc: Value = serde_json::from_slice(raw).map_err(|_| Error::Changed)?;
    if doc["asset"]["version"] != "2.0" {
        return Err(Error::Unsupported);
    }
    emit("scene.json".into(), raw)?;
    let buffers = array(&doc["buffers"]);
    let internal = buffers.first().is_some_and(|v| v.get("uri").is_none());
    let bin = match (internal, bin) {
        (true, Some(b)) => {
            let n = number(&buffers[0]["byteLength"])?;
            if n == 0 || n > b.len() || b.len() - n > 3 || b[n..].iter().any(|x| *x != 0) {
                return Err(Error::Changed);
            }
            emit("buffer.bin".into(), &b[..n])?;
            &b[..n]
        }
        (false, None) => &[][..],
        _ => return Err(Error::Changed),
    };
    let images = array(&doc["images"]);
    let external = buffers
        .iter()
        .chain(images)
        .filter_map(|v| v["uri"].as_str())
        .any(|s| !s.starts_with("data:"));
    for (i, image) in images.iter().enumerate() {
        if let Some(ix) = image.get("bufferView")
            && let Some(b) = view(&doc, ix, bin)?
        {
            let suffix = match image["mimeType"].as_str() {
                Some("image/png") => "png",
                Some("image/jpeg") => "jpg",
                Some("image/webp") => "webp",
                Some("image/ktx2") => "ktx2",
                Some("image/avif") => "avif",
                _ => "bin",
            };
            emit(format!("images/{i}.{suffix}"), b)?;
        }
    }
    for (i, mesh) in array(&doc["meshes"]).iter().enumerate() {
        for (j, part) in array(&mesh["primitives"]).iter().enumerate() {
            if let Some(d) = part["extensions"].get("KHR_draco_mesh_compression")
                && let Some(b) = view(&doc, &d["bufferView"], bin)?
            {
                emit(format!("draco/{i}-{j}.drc"), b)?;
            }
        }
    }
    if !external {
        if internal {
            doc["buffers"][0]["uri"] = "buffer.bin".into();
        }
        emit(
            "scene.gltf".into(),
            &serde_json::to_vec(&doc).map_err(|_| Error::Changed)?,
        )?;
        let meshopt = array(&doc["extensionsUsed"])
            .iter()
            .any(|ext| ext == "EXT_meshopt_compression");
        drop(doc);
        p.check()?;
        if let Ok(mesh) = geometry(&data, p, meshopt) {
            let mut obj = Vec::new();
            for [x, y, z] in &mesh.points {
                writeln!(obj, "v {x} {y} {z}")?;
            }
            for [a, b, c] in &mesh.faces {
                writeln!(obj, "f {} {} {}", a + 1, b + 1, c + 1)?;
            }
            emit("geometry.obj".into(), &obj)?;
            if let Mode::List(index) = mode {
                index.data.mesh = Some(mesh)
            }
        }
    }
    p.check()
}
