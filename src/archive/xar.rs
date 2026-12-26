//! XAR v1. Offsets are relative to the heap, following the compressed XML table.
//! Checksums verify stored data only. Never execute package content.
use super::{
    extended::{Mode, codec, other},
    *,
};
use digest::{Digest, DynDigest};
use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use roxmltree::Node;
use sha1::Sha1;
use std::io::{Seek, SeekFrom};

const MAX_TABLE: u64 = 32 << 20;
fn child<'a>(node: Node<'a, 'a>, tag: &str) -> Option<Node<'a, 'a>> {
    node.children().find(|c| c.has_tag_name(tag))
}
fn field<'a>(node: Node<'a, 'a>, tag: &str) -> Result<&'a str> {
    child(node, tag)
        .and_then(|n| n.text())
        .ok_or(Error::Changed)
}
fn number(node: Node<'_, '_>, tag: &str) -> Result<u64> {
    field(node, tag)?.parse().map_err(other)
}
fn hash(style: &str) -> Result<Box<dyn DynDigest>> {
    Ok(match style {
        "sha1" => Box::<Sha1>::default(),
        "md5" => Box::<md5::Md5>::default(),
        "sha256" => Box::<sha2::Sha256>::default(),
        "sha512" => Box::<sha2::Sha512>::default(),
        _ => return Err(Error::Unsupported),
    })
}
struct Checked<R> {
    inner: R,
    hash: Option<Box<dyn DynDigest>>,
}
impl<R: Read> Read for Checked<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        if let Some(h) = &mut self.hash {
            h.update(&buf[..n]);
        }
        Ok(n)
    }
}
impl<R> Checked<R> {
    fn new(inner: R, node: Option<Node<'_, '_>>) -> Result<Self> {
        let hash = node
            .map(|n| hash(n.attribute("style").unwrap_or("")))
            .transpose()?;
        Ok(Self { inner, hash })
    }
    fn check(self, node: Option<Node<'_, '_>>) -> Result<R> {
        if let Some(h) = self.hash {
            let value = node.and_then(|n| n.text()).ok_or(Error::Changed)?;
            let sum = h.finalize();
            if value.len() != sum.len() * 2
                || !value.is_ascii()
                || sum
                    .iter()
                    .enumerate()
                    .any(|(i, &b)| u8::from_str_radix(&value[i * 2..i * 2 + 2], 16) != Ok(b))
            {
                return Err(Error::Changed);
            }
        }
        Ok(self.inner)
    }
}

pub(super) fn visit(mut file: File, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    let total = file.metadata()?.len();
    let mut header = [0; 28];
    file.read_exact(&mut header)?;
    let start = u16::from_be_bytes([header[4], header[5]]) as u64;
    if &header[..4] != b"xar!" || start < 28 || header[6..8] != [0, 1] {
        return Err(Error::Unsupported);
    }
    let packed = u64::from_be_bytes(header[8..16].try_into().unwrap());
    let size = u64::from_be_bytes(header[16..24].try_into().unwrap());
    let alg = u32::from_be_bytes(header[24..].try_into().unwrap());
    if packed > MAX_TABLE || size > MAX_TABLE || start + packed > total {
        return Err(Error::Limit);
    }
    let heap = start + packed;
    file.seek(SeekFrom::Start(start))?;
    let mut raw = vec![0; packed as usize];
    file.read_exact(&mut raw)?;
    let mut xml = String::new();
    ZlibDecoder::new(raw.as_slice())
        .take(size + 1)
        .read_to_string(&mut xml)?;
    if xml.len() as u64 != size {
        return Err(Error::Changed);
    }
    let doc = roxmltree::Document::parse_with_options(
        &xml,
        roxmltree::ParsingOptions {
            nodes_limit: 1_000_000,
            ..Default::default()
        },
    )
    .map_err(other)?;
    let toc = child(doc.root_element(), "toc").ok_or(Error::Changed)?;
    if alg != 0 {
        let checksum = child(toc, "checksum").ok_or(Error::Changed)?;
        let style = checksum.attribute("style").ok_or(Error::Changed)?;
        if !matches!(
            (alg, style),
            (1, "sha1") | (2, "md5") | (3, "sha256" | "sha512")
        ) {
            return Err(Error::Unsupported);
        }
        let mut digest = hash(style)?;
        digest.update(&raw);
        let expected = digest.finalize();
        let at = number(checksum, "offset")?;
        if at > total - heap || number(checksum, "size")? != expected.len() as u64 {
            return Err(Error::Changed);
        }
        file.seek(SeekFrom::Start(heap + at))?;
        let mut actual = vec![0; expected.len()];
        file.read_exact(&mut actual)?;
        if actual[..] != expected[..] {
            return Err(Error::Changed);
        }
    }
    for node in toc.descendants().filter(|n| n.has_tag_name("file")) {
        p.check()?;
        let mut parts = vec![];
        for item in node.ancestors().take_while(|n| n.has_tag_name("file")) {
            let name = field(item, "name")?;
            if name.contains(['/', '\\'])
                || name == "."
                || parts.len() >= 128
                || child(item, "name").unwrap().attribute("enctype").is_some()
            {
                return Err(Error::Unsafe(name.into()));
            }
            parts.push(name);
        }
        parts.reverse();
        let name = parts.join("/");
        let dir = match field(node, "type")? {
            "file" => false,
            "directory" => true,
            _ => return Err(Error::Unsafe(name)),
        };
        let mut e = Entry {
            name,
            dir,
            size: 0,
            packed: Some(0),
            encrypted: false,
        };
        let Some(data) = child(node, "data") else {
            mode.entry(e, &mut io::empty())?;
            continue;
        };
        let at = number(data, "offset")?;
        let len = number(data, "length")?;
        e.size = number(data, "size")?;
        e.packed = Some(len);
        if dir || at > total - heap || len > total - heap - at {
            return Err(Error::Changed);
        }
        if !mode.wants(&e.name)? {
            mode.entry(e, &mut io::empty())?;
            continue;
        }
        file.seek(SeekFrom::Start(heap + at))?;
        let archived = child(data, "archived-checksum");
        let extracted = child(data, "extracted-checksum");
        let mut input = Checked::new((&mut file).take(len), archived)?;
        let encoding = child(data, "encoding")
            .and_then(|n| n.attribute("style"))
            .unwrap_or("application/octet-stream");
        let decoded: Box<dyn Read + '_> = match encoding {
            "application/octet-stream" => Box::new(&mut input),
            style => {
                let id = match style {
                    "application/x-gzip" => "zlib",
                    "application/x-bzip2" => "bzip2",
                    "application/x-lzma" => "lzma",
                    "application/x-xz" => "xz",
                    _ => return Err(Error::Unsupported),
                };
                Box::new(stuffr::decode_reader(
                    codec(id)?,
                    &mut input,
                    &stuffr::DecodeOpts {
                        memory_limit: Some(512 << 20),
                        ..Default::default()
                    },
                )?)
            }
        };
        let mut plain = Checked::new(decoded, extracted)?;
        mode.entry(e, &mut plain)?;
        drop(plain.check(extracted)?);
        if input.check(archived)?.limit() != 0 {
            return Err(Error::Changed);
        }
    }
    Ok(())
}

pub(super) fn write(
    out: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    p: &Progress,
) -> Result<()> {
    // The table precedes its data. Spool the compressed bytes once, never in RAM.
    if entries.len() > 40_000 {
        return Err(Error::Limit);
    }
    let mut heap = tempfile::tempfile()?;
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><xar><toc><checksum style="sha1"><offset>0</offset><size>20</size></checksum>"#,
    );
    let mut depth = 0;
    let mut buf = [0u8; 65536];
    for (i, (e, path)) in entries.iter().zip(paths).enumerate() {
        p.check()?;
        let d = e.name.matches('/').count();
        while depth > d {
            xml.push_str("</file>");
            depth -= 1;
        }
        let name = e
            .name
            .rsplit('/')
            .next()
            .unwrap()
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        xml.push_str(&format!(r#"<file id="{}"><name>{name}</name>"#, i + 1));
        if e.dir {
            xml.push_str("<type>directory</type><mode>0755</mode>");
            depth += 1;
        } else {
            xml.push_str("<type>file</type><mode>0644</mode>");
            if e.size > 0 {
                let start = heap.stream_position()?;
                let mut input = pack::input(path, e, p)?;
                let mut encoder = ZlibEncoder::new(&mut heap, Compression::default());
                let mut sum = Sha1::new();
                loop {
                    let n = input.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    Digest::update(&mut sum, &buf[..n]);
                    encoder.write_all(&buf[..n])?;
                }
                encoder.finish()?;
                let len = heap.stream_position()? - start;
                use std::fmt::Write as _;
                write!(xml,r#"<data><length>{len}</length><offset>{}</offset><size>{}</size><encoding style="application/x-gzip"/><extracted-checksum style="sha1">"#,20+start,e.size).unwrap();
                for b in sum.finalize() {
                    write!(xml, "{b:02x}").unwrap();
                }
                xml.push_str("</extracted-checksum></data>");
            }
            xml.push_str("</file>");
        }
        if xml.len() as u64 > MAX_TABLE {
            return Err(Error::Limit);
        }
    }
    xml.push_str(&"</file>".repeat(depth));
    xml.push_str("</toc></xar>");
    let mut table = ZlibEncoder::new(Vec::new(), Compression::default());
    table.write_all(xml.as_bytes())?;
    let compressed = table.finish()?;
    if xml.len() as u64 > MAX_TABLE || compressed.len() as u64 > MAX_TABLE {
        return Err(Error::Limit);
    }
    out.write_all(b"xar!\x00\x1c\x00\x01")?;
    out.write_all(&(compressed.len() as u64).to_be_bytes())?;
    out.write_all(&(xml.len() as u64).to_be_bytes())?;
    out.write_all(&1u32.to_be_bytes())?;
    out.write_all(&compressed)?;
    out.write_all(&Sha1::digest(&compressed))?;
    heap.rewind()?;
    loop {
        p.check()?;
        let n = heap.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
    }
    Ok(())
}
