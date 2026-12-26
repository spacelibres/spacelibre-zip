//! WIM v1.13, one data image, independent XPRESS-Huffman chunks. The
//! resource directory addresses each unnamed stream by SHA-1 as required
//! by WIM. It is a content identifier, not an authenticity guarantee.
use super::{
    extended::{Mode, other},
    images::{self, Source, Tree},
    *,
};
use atlas_fs_core::io::block::BlockSource;
use compcol::{Encoder, Status};
use sha1::{Digest, Sha1};
use std::{
    collections::HashMap,
    io::{Seek, SeekFrom},
};

mod solid;
mod variants;
pub(super) use variants::{first, join, split};
const HEADER: usize = 208;
const CHUNK: usize = 32768;
const MAX_META: u64 = 128 << 20;
type Hash = [u8; 20];

pub(super) fn visit(file: File, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    let mut file = file;
    let header = variants::header(&mut file)?;
    let file = if header[12..16] == 0xe00u32.to_le_bytes() || header[18] & 8 != 0 {
        solid::normalize(file, header, p, matches!(mode, Mode::List(_)))?
    } else {
        file
    };
    let src = Source::new(file)?;
    let limits = atlas_wim::Limits {
        max_entries: MAX_FILES as u64,
        max_metadata: MAX_META,
        max_output: MAX_BYTES,
    };
    let image = atlas_wim::Wim::parse(&src, &limits).map_err(other)?;
    if image.parts() != (1, 1) {
        return Err(Error::Unsupported);
    }
    // Resource indices in the reader skip metadata and free records.
    let mut header = [0; HEADER];
    src.read_at(0, &mut header).map_err(other)?;
    let n = u64::from_le_bytes(header[48..56].try_into().unwrap()) & 0x00ff_ffff_ffff_ffff;
    let offset = u64::from_le_bytes(header[56..64].try_into().unwrap());
    if n > MAX_META || n % 50 != 0 {
        return Err(Error::Changed);
    }
    let mut raw = vec![0; n as usize];
    src.read_at(offset, &mut raw).map_err(other)?;
    let hashes: Vec<Hash> = raw
        .as_chunks::<50>()
        .0
        .iter()
        .filter(|r| r[7] & 3 == 0)
        .map(|r| r[30..50].try_into().unwrap())
        .collect();
    for item in image.entries() {
        p.check()?;
        let e = Entry {
            name: item.path.clone(),
            dir: match item.kind {
                atlas_wim::Kind::File => false,
                atlas_wim::Kind::Dir => true,
                _ => return Err(Error::Unsafe(item.path.clone())),
            },
            size: item.size,
            packed: None,
            encrypted: false,
        };
        match item.data {
            atlas_wim::Data::Missing => return Err(Error::Changed),
            atlas_wim::Data::None => mode.entry(e, &mut io::empty())?,
            atlas_wim::Data::Resource(id) => {
                let hash = *hashes.get(id as usize).ok_or(Error::Changed)?;
                images::member(mode, e, p, Some(hash), |w| {
                    image.extract(&src, id, w, &limits).map_err(other)
                })?;
            }
        }
    }
    Ok(())
}

struct Resource {
    start: u64,
    len: u64,
    size: u64,
    flags: u8,
    hash: Hash,
    refs: u32,
}
impl Resource {
    fn descriptor(&self) -> [u8; 24] {
        let mut b = [0; 24];
        b[..8].copy_from_slice(&self.len.to_le_bytes());
        b[7] = self.flags;
        b[8..16].copy_from_slice(&self.start.to_le_bytes());
        b[16..].copy_from_slice(&self.size.to_le_bytes());
        b
    }
    fn plain(out: &mut File, data: &[u8]) -> Result<Self> {
        let start = out.stream_position()?;
        out.write_all(data)?;
        Ok(Self {
            start,
            len: data.len() as u64,
            size: data.len() as u64,
            flags: 2,
            hash: Sha1::digest(data).into(),
            refs: 1,
        })
    }
    fn record(&self, table: &mut Vec<u8>) {
        table.extend(self.descriptor());
        table.extend(1u16.to_le_bytes());
        table.extend(self.refs.to_le_bytes());
        table.extend(self.hash);
    }
}

fn blob(out: &mut File, tree: &Tree<'_>, i: usize, p: &Progress) -> Result<Resource> {
    let e = &tree.entries[i];
    let path = &tree.paths[i];
    let mut reader = pack::input(path, e, p)?;
    let start = out.stream_position()?;
    let width = if e.size > u32::MAX as u64 { 8 } else { 4 };
    let count = e.size.div_ceil(CHUNK as u64);
    let mut offsets = Vec::with_capacity((count as usize - 1) * width);
    let data = start + ((count as usize - 1) * width) as u64;
    out.seek(SeekFrom::Start(data))?;
    let mut buf = vec![0; CHUNK];
    let mut packed = vec![0; CHUNK * 3];
    let mut digest = Sha1::new();
    let mut written = 0u64;
    for index in 0..count {
        if index != 0 {
            offsets.extend_from_slice(&written.to_le_bytes()[..width]);
        }
        let size = (e.size - index * CHUNK as u64).min(CHUNK as u64) as usize;
        let input = &mut buf[..size];
        reader.read_exact(input)?;
        digest.update(&*input);
        let mut enc = compcol::xpress_huffman::Encoder::new();
        let (used, _) = enc.encode(input, &mut packed).map_err(other)?;
        let (end, status) = enc.finish(&mut packed).map_err(other)?;
        if status != Status::StreamEnd
            || used.consumed != size
            || used.written != 0
            || end.written < 4
        {
            return Err(Error::Changed);
        }
        // The standalone codec prepends a length. WIM has that information
        // in the resource descriptor, so the chunk starts at the code table.
        let encoded = &packed[4..end.written];
        let chunk = if encoded.len() < size { encoded } else { input };
        out.write_all(chunk)?;
        written += chunk.len() as u64;
    }
    let hash = digest.finalize().into();
    let end = data + written;
    out.seek(SeekFrom::Start(start))?;
    if end - start >= e.size {
        // Reuse the existing bytes for a single incompressible chunk.
        if count == 1 && written == e.size {
            out.seek(SeekFrom::Start(end))?;
        } else {
            let mut uncompressed = File::open(path)?;
            let mut check = Sha1::new();
            let mut left = e.size;
            while left > 0 {
                p.check()?;
                let n = left.min(CHUNK as u64) as usize;
                uncompressed.read_exact(&mut buf[..n])?;
                check.update(&buf[..n]);
                out.write_all(&buf[..n])?;
                left -= n as u64;
            }
            if Hash::from(check.finalize()) != hash {
                return Err(Error::Changed);
            }
            out.set_len(start + e.size)?;
        }
        return Ok(Resource {
            start,
            len: e.size,
            size: e.size,
            flags: 0,
            hash,
            refs: 1,
        });
    }
    out.write_all(&offsets)?;
    out.seek(SeekFrom::Start(end))?;
    Ok(Resource {
        start,
        len: end - start,
        size: e.size,
        flags: 4,
        hash,
        refs: 1,
    })
}

fn dentry(meta: &mut Vec<u8>, name: &str, dir: bool, hash: Hash) -> Result<usize> {
    let at = meta.len();
    let units: Vec<_> = name.encode_utf16().collect();
    if units.len() > 255 {
        return Err(Error::Limit);
    }
    let len = (104 + units.len() * 2).next_multiple_of(8);
    if at + len > MAX_META as usize {
        return Err(Error::Limit);
    }
    meta.resize(at + len, 0);
    let d = &mut meta[at..];
    d[..8].copy_from_slice(&(len as u64).to_le_bytes());
    d[8] = if dir { 0x10 } else { 0x20 };
    d[12..16].fill(255); // no security descriptor
    d[64..84].copy_from_slice(&hash);
    d[100..102].copy_from_slice(&((units.len() * 2) as u16).to_le_bytes());
    for (pair, u) in d[102..].chunks_mut(2).zip(units) {
        pair.copy_from_slice(&u.to_le_bytes());
    }
    Ok(at)
}

pub(super) fn write(out: &mut File, tree: &Tree<'_>, p: &Progress, esd: bool) -> Result<()> {
    let mut header = [0; HEADER];
    header[..8].copy_from_slice(atlas_wim::MAGIC);
    header[8..12].copy_from_slice(&(HEADER as u32).to_le_bytes());
    header[12..16].copy_from_slice(&0x10d00u32.to_le_bytes());
    header[16..20].copy_from_slice(&0x20002u32.to_le_bytes());
    header[20..24].copy_from_slice(&(CHUNK as u32).to_le_bytes());
    if esd {
        header[12..16].copy_from_slice(&0xe00u32.to_le_bytes());
        header[16..20].copy_from_slice(&0x80002u32.to_le_bytes());
        header[20..24].copy_from_slice(&131072u32.to_le_bytes());
    }
    getrandom::fill(&mut header[24..40]).map_err(other)?;
    header[40] = 1;
    header[42] = 1;
    header[44] = 1;
    out.write_all(&header)?;
    let mut raw = esd.then(tempfile::tempfile).transpose()?;
    let mut blobs: Vec<Resource> = vec![];
    let mut seen: HashMap<Hash, usize> = HashMap::new();
    let mut meta = 8u64.to_le_bytes().to_vec();
    let root = dentry(&mut meta, "", true, [0; 20])?;
    meta.extend([0; 8]);
    let mut pending = vec![("", root)];
    let mut dirs = 0;
    while let Some((parent, at)) = pending.pop() {
        p.check()?;
        let Some(indices) = tree.children.get(parent) else {
            continue;
        };
        let sub = (meta.len() as u64).to_le_bytes();
        meta[at + 16..at + 24].copy_from_slice(&sub);
        for &i in indices {
            let e = &tree.entries[i];
            let mut hash = [0; 20];
            if !e.dir && e.size != 0 {
                let res = if let Some(raw) = &mut raw {
                    solid::stage(raw, tree, i, p)?
                } else {
                    blob(out, tree, i, p)?
                };
                hash = res.hash;
                if let Some(&index) = seen.get(&hash) {
                    blobs[index].refs += 1;
                    let out = raw.as_mut().unwrap_or(out);
                    out.set_len(res.start)?;
                    out.seek(SeekFrom::Start(res.start))?;
                } else {
                    seen.insert(hash, blobs.len());
                    blobs.push(res);
                }
            }
            let pos = dentry(&mut meta, images::base(&e.name), e.dir, hash)?;
            if e.dir {
                dirs += 1;
                pending.push((&e.name, pos));
            }
        }
        meta.extend([0; 8]);
    }
    let solid = raw.map(|f| solid::encode(out, f, p)).transpose()?.flatten();
    let metadata = Resource::plain(out, &meta)?;
    let mut table = vec![];
    metadata.record(&mut table);
    if let Some(solid) = solid {
        solid.record(&mut table);
    }
    for res in blobs {
        res.record(&mut table);
    }
    header[48..72].copy_from_slice(&Resource::plain(out, &table)?.descriptor());
    let end = out.stream_position()?;
    let files = tree.entries.len() - dirs;
    let size = p.total.load(Relaxed);
    let xml = format!(
        "\u{feff}<WIM><TOTALBYTES>{end}</TOTALBYTES><IMAGE INDEX=\"1\"><NAME>spacelibre ZIP</NAME><DIRCOUNT>{dirs}</DIRCOUNT><FILECOUNT>{files}</FILECOUNT><TOTALBYTES>{size}</TOTALBYTES></IMAGE></WIM>"
    );
    let data: Vec<u8> = xml.encode_utf16().flat_map(u16::to_le_bytes).collect();
    header[72..96].copy_from_slice(&Resource::plain(out, &data)?.descriptor());
    out.rewind()?;
    out.write_all(&header)?;
    Ok(())
}
