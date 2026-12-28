use serde_json::{Value, json};
use spacelibre_zip::archive::{self, Progress};
use std::{fs, io::Write, path::Path};
fn glb(doc: Value, mut bin: Vec<u8>) -> Vec<u8> {
    let mut data = serde_json::to_vec(&doc).unwrap();
    while !data.len().is_multiple_of(4) {
        data.push(32)
    }
    while !bin.len().is_multiple_of(4) {
        bin.push(0)
    }
    let mut bytes = b"glTF\x02\0\0\0".to_vec();
    bytes.extend(((28 + data.len() + bin.len()) as u32).to_le_bytes());
    for (kind, b) in [(b"JSON", data), (b"BIN\0", bin)] {
        bytes.extend((b.len() as u32).to_le_bytes());
        bytes.extend(kind);
        bytes.extend(b);
    }
    bytes
}
fn sample() -> (Value, Vec<u8>) {
    let data = [0f32, 0., 0., 1., 0., 0., 0., 1., 0.]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
    (
        json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":36}],
    "bufferViews":[{"buffer":0,"byteLength":36}],
    "accessors":[{"componentType":5126,"type":"VEC3","count":3,"bufferView":0,"min":[0,0,0],"max":[1,1,0]}],
    "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],
    "nodes":[{"mesh":0,"translation":[3,0,0]}],"scenes":[{"nodes":[0]}],"scene":0}),
        data,
    )
}
#[test]
fn triangle_and_selection() {
    let d = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let path = d.path().join("model.glb");
    let (json, bin) = sample();
    fs::write(&path, glb(json, bin)).unwrap();
    let cat = archive::inspect(&path, "", &p).unwrap();
    let mesh = cat.mesh.as_ref().unwrap();
    assert_eq!(mesh.faces, [[0, 1, 2]]);
    assert_eq!(mesh.points[0], [3., 0., 0.]);
    let root = archive::unpack(
        &path,
        &cat,
        "",
        &["geometry.obj".into()].into(),
        Some(d.path()),
        &p,
    )
    .unwrap()
    .unwrap();
    assert!(
        fs::read_to_string(root.join("geometry.obj"))
            .unwrap()
            .contains("f 1 2 3")
    );
    assert!(!root.join("buffer.bin").exists());
}
#[test]
fn reject_corruption_and_do_not_follow_uris() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("test.glb");
    let p = Progress::default();
    let (mut doc, bin) = sample();
    let bytes = glb(doc.clone(), bin.clone());
    for offset in [0, 4, 8, 12, 16, bytes.len() - 44, bytes.len() - 40] {
        let mut bad = bytes.clone();
        bad[offset..offset + 4].fill(0xff);
        fs::write(&path, bad).unwrap();
        assert!(archive::inspect(&path, "", &p).is_err(), "{offset}");
    }
    doc["images"] = json!([{"bufferView":9,"mimeType":"image/png"}]);
    fs::write(&path, glb(doc.clone(), bin.clone())).unwrap();
    assert!(archive::inspect(&path, "", &p).is_err());
    doc["images"] = json!([{"uri":"../../outside.png"}]);
    fs::write(&path, glb(doc, bin)).unwrap();
    let cat = archive::inspect(&path, "", &p).unwrap();
    assert!(cat.mesh.is_none());
    assert_eq!(cat.entries.len(), 2);
}
#[test]
fn zip_model_package_profiles() {
    let p = Progress::default();
    let d = tempfile::tempdir().unwrap();
    for (ext, member) in [
        ("3mf", "3D/3dmodel.model"),
        ("usdz", "Scene.usda"),
        ("kmz", "doc.kml"),
        ("fcstd", "Document.xml"),
        ("slpk", "3dSceneLayer.json.gz"),
        ("3tz", "tileset.json"),
        ("ifczip", "model.ifc"),
        ("3dxml", "Manifest.xml"),
        ("zae", "manifest.xml"),
    ] {
        let path = d.path().join(format!("test.{ext}"));
        let fmt = archive::format(&path).unwrap();
        assert!(!fmt.writable());
        let mut file = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        file.start_file(
            member,
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
        file.write_all(b"sample").unwrap();
        file.finish().unwrap();
        let cat = archive::inspect(&path, "", &p).unwrap();
        let root = archive::unpack(&path, &cat, "", &Default::default(), Some(d.path()), &p)
            .unwrap()
            .unwrap();
        assert_eq!(fs::read(root.join(member)).unwrap(), b"sample");
    }
}
#[test]
#[ignore = "Use the official Khronos glTF-Sample-Assets checkout as GLB_SAMPLES"]
fn khronos_models() {
    let base = std::env::var_os("GLB_SAMPLES").unwrap();
    let base = Path::new(&base);
    let dir = tempfile::tempdir().unwrap();
    let mut doc: Value = serde_json::from_slice(&fs::read(base.join("Box.gltf")).unwrap()).unwrap();
    doc["buffers"][0].as_object_mut().unwrap().remove("uri");
    let draco = glb(doc, fs::read(base.join("Box.bin")).unwrap());
    fs::write(dir.path().join("Draco.glb"), draco).unwrap();
    let mut ext: Value =
        serde_json::from_slice(&fs::read(base.join("Meshopt-EXT.gltf")).unwrap()).unwrap();
    ext["buffers"][0].as_object_mut().unwrap().remove("uri");
    fs::write(
        dir.path().join("BrainStem.glb"),
        glb(ext, fs::read(base.join("Meshopt-EXT.bin")).unwrap()),
    )
    .unwrap();
    for file in [
        "Box",
        "BrainStem",
        "Draco",
        "BoxTextured",
        "Duck",
        "CesiumMilkTruck",
        "Avocado",
    ] {
        let path = if matches!(file, "Draco" | "BrainStem") {
            dir.path()
        } else {
            base
        }
        .join(format!("{file}.glb"));
        let p = Progress::default();
        let cat = archive::inspect(&path, "", &p).unwrap();
        let mesh = cat.mesh.as_ref().expect(file);
        println!("{} {} {}", file, mesh.points.len(), mesh.faces.len());
        if matches!(file, "Box" | "Draco") {
            assert_eq!(mesh.faces.len(), 12);
        }
        let root = archive::unpack(&path, &cat, "", &Default::default(), Some(dir.path()), &p)
            .unwrap()
            .unwrap();
        if file == "Draco" {
            assert!(root.join("draco/0-0.drc").exists())
        }
        if file == "Duck" {
            assert!(root.join("images/0.png").exists())
        }
        assert!(root.join("geometry.obj").exists());
    }
}
#[test]
fn unitypackage_preserves_original_paths() {
    let d = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let guid = d.path().join("00000000000000000000000000000001");
    fs::create_dir(&guid).unwrap();
    fs::write(guid.join("asset"), b"data").unwrap();
    fs::write(guid.join("pathname"), b"Assets/Scene.obj").unwrap();
    let tar = d.path().join("assets.tar.gz");
    archive::create(std::slice::from_ref(&guid), &tar, 6, "", &p).unwrap();
    let package = d.path().join("assets.unitypackage");
    fs::rename(tar, &package).unwrap();
    let cat = archive::inspect(&package, "", &p).unwrap();
    let root = archive::unpack(&package, &cat, "", &Default::default(), Some(d.path()), &p)
        .unwrap()
        .unwrap();
    assert_eq!(
        fs::read(root.join(guid.file_name().unwrap()).join("asset")).unwrap(),
        b"data"
    );
    assert!(!root.join("Assets").exists());
}
// The selected payload hashes were independently obtained with bsdtar.
#[test]
#[ignore = "Provide original upstream package samples in GLB_SAMPLES (see docs/model-support.md)"]
fn external_model_packages() {
    use sha2::{Digest, Sha256};
    let base = std::env::var_os("GLB_SAMPLES").unwrap();
    let temp = tempfile::tempdir().unwrap();
    for (name, key, want) in [
        (
            "pyramid.3mf",
            "3D/3dmodel.model",
            "0D95D69B0F9596CD76879E82114601DD1BEC2D6AC33937944D51A6CC7AB529F1",
        ),
        (
            "Helix.3mf",
            "3D/3dmodel.model",
            "80BBD9508051F3278080D157EF849D3E3FA5C01FC1CE1145F3387CF4F738CDFF",
        ),
        (
            "backup.usdz",
            "anchored_refs.usdz",
            "E69FA919BB83D915B5C271DFBA0E66D76E2F40CFB9A571AFEEF7DDE7E9334759",
        ),
        (
            "basic.ifczip",
            "export.ifc",
            "4478036556028C6F94E71588012692F0B971370F1D4084A492795B51E912602A",
        ),
        (
            "EngineBlock.FCStd",
            "Document.xml",
            "AC8C7E83C609BB3EDBC9E78172B965B8FB56EC18B05A0CAD83350B038E398091",
        ),
    ] {
        let path = Path::new(&base).join(name);
        let p = Progress::default();
        let cat = archive::inspect(&path, "", &p).unwrap();
        let root = archive::unpack(&path, &cat, "", &Default::default(), Some(temp.path()), &p)
            .unwrap()
            .unwrap();
        let bytes = fs::read(root.join(key)).unwrap();
        assert_eq!(
            Sha256::digest(bytes)
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect::<String>(),
            want,
            "{name}"
        );
        println!("{name} {}", cat.entries.len());
    }
}
