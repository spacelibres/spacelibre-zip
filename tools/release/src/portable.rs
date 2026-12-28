//! Write standard ZIP32 entries with independent DEFLATE segments. update.map
//! indexes compressed bytes only; no server-supplied path is used by the client.
use super::{Cursor, Digest, Read, Sha256, ZipArchive};
#[path = "../../../src/delivery/blocks.rs"]
pub(super) mod blocks;
use blocks::*;

struct Entry {
    name: String,
    crc: u32,
    size: u32,
    method: u16,
    data: Vec<u8>,
    mode: u32,
}
fn u16le(out: &mut Vec<u8>, n: u16) {
    out.extend(n.to_le_bytes())
}
fn u32le(out: &mut Vec<u8>, n: u32) {
    out.extend(n.to_le_bytes())
}
fn small(n: usize) -> u32 {
    u32::try_from(n).unwrap()
}
impl Entry {
    fn header(&self, out: &mut Vec<u8>, offset: Option<u32>) {
        if offset.is_some() {
            u32le(out, 0x02014b50);
            u16le(out, 0x0314);
        } else {
            u32le(out, 0x04034b50);
        }
        for n in [20, 0x800, self.method, 0, 33] {
            u16le(out, n);
        }
        for n in [self.crc, small(self.data.len()), self.size] {
            u32le(out, n);
        }
        u16le(out, u16::try_from(self.name.len()).unwrap());
        u16le(out, 0);
        if let Some(start) = offset {
            out.extend([0; 6]);
            u32le(out, self.mode << 16);
            u32le(out, start);
        }
        out.extend(self.name.as_bytes());
    }
}
fn file(mut f: zip::read::ZipFile<'_, Cursor<&[u8]>>) -> Vec<u8> {
    assert!(f.is_file() && !f.is_symlink() && f.size() <= 192 << 20);
    let mut data = Vec::new();
    f.read_to_end(&mut data).unwrap();
    data
}
pub fn build(input: &[u8], exe: &str) -> (Vec<u8>, Vec<u8>) {
    let mut source = ZipArchive::new(Cursor::new(input)).unwrap();
    let launcher = if exe.ends_with(".exe") {
        "installer.exe"
    } else {
        "installer"
    };
    let stub = file(source.by_name(launcher).unwrap());
    let mut entries = Vec::new();
    let mut map = MAGIC.to_vec();
    let mut pos = 0;
    let mut names: Vec<_> = source
        .file_names()
        .map(|f| f.unwrap().to_string())
        .collect();
    names.sort();
    for name in names {
        if name == launcher || name.ends_with('/') {
            continue;
        }
        assert!(
            !name.contains(['\\', ':']) && name.split('/').all(|p| !matches!(p, "" | "." | ".."))
        );
        assert_ne!(name.as_bytes(), INDEX);
        let input = file(source.by_name(&name).unwrap());
        let mut data = Vec::new();
        pos += 30 + name.len();
        encode(&input, |packed| {
            u32le(&mut map, small(pos + data.len()));
            u32le(&mut map, small(packed.len()));
            map.extend(Sha256::digest(packed));
            data.extend(packed);
        })
        .unwrap();
        data.extend([3, 0]);
        pos += data.len();
        let mode = if name == exe || name == exe.replace("spacelibre-zip", "spacelibre-zip-mcp") {
            0o100755
        } else {
            0o100644
        };
        entries.push(Entry {
            name,
            crc: crc32fast::hash(&input),
            size: small(input.len()),
            method: 8,
            data,
            mode,
        });
    }
    assert!(map.len() <= MAX_INDEX && (map.len() - 4).is_multiple_of(RECORD));
    entries.insert(
        0,
        Entry {
            name: String::from_utf8(INDEX.to_vec()).unwrap(),
            crc: crc32fast::hash(&map),
            size: small(map.len()),
            method: 0,
            data: map,
            mode: 0o100644,
        },
    );
    let mut output = Vec::new();
    let mut directory = Vec::new();
    for e in &entries {
        e.header(&mut directory, Some(small(output.len())));
        e.header(&mut output, None);
        output.extend(&e.data);
    }
    assert_eq!(output.len(), HEADER + entries[0].data.len() + pos);
    let start = small(output.len());
    output.extend(&directory);
    u32le(&mut output, 0x06054b50);
    u32le(&mut output, 0);
    let count = u16::try_from(entries.len()).unwrap();
    u16le(&mut output, count);
    u16le(&mut output, count);
    u32le(&mut output, small(directory.len()));
    u32le(&mut output, start);
    u16le(&mut output, 0);
    // Verify every entry against its original before creating any installer.
    let mut result = ZipArchive::new(Cursor::new(output.as_slice())).unwrap();
    assert_eq!(result.len(), entries.len());
    for e in entries.iter().skip(1) {
        assert!(
            file(result.by_name(&e.name).unwrap()) == file(source.by_name(&e.name).unwrap()),
            "repack mismatch {}",
            e.name
        );
    }
    (output, stub)
}
#[test]
fn external_reader_roundtrip() {
    use std::io::Write;
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for name in ["installer", "spacelibre-zip", "docs/a"] {
        z.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(
            &(0..300000u32)
                .flat_map(u32::to_le_bytes)
                .collect::<Vec<_>>(),
        )
        .unwrap();
    }
    let input = z.finish().unwrap().into_inner();
    let (packed, _) = build(&input, "spacelibre-zip");
    assert_eq!(packed, build(&input, "spacelibre-zip").0);
    assert_eq!(&packed[30..HEADER], INDEX);
}
