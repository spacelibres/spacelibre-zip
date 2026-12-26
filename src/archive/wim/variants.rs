//! Native SWM. Resources stay intact, metadata lives on disk one.
use super::*;
pub(super) type Header = [u8; HEADER];
pub(super) fn num(b: &[u8]) -> u64 {
    u64::from_le_bytes(b[..8].try_into().unwrap())
}
pub(super) fn len(b: &[u8]) -> u64 {
    num(b) & 0x00ff_ffff_ffff_ffff
}
fn id(h: &Header) -> usize {
    u16::from_le_bytes(h[40..42].try_into().unwrap()) as usize
}
fn count(h: &Header) -> usize {
    u16::from_le_bytes(h[42..44].try_into().unwrap()) as usize
}
pub(super) fn header(f: &mut File) -> Result<Header> {
    f.rewind()?;
    let mut h = [0; HEADER];
    f.read_exact(&mut h)?;
    if &h[..8] != atlas_wim::MAGIC
        || id(&h) == 0
        || id(&h) > count(&h)
        || count(&h) > volumes::MAX_PARTS
    {
        return Err(Error::Changed);
    }
    Ok(h)
}
pub(super) fn read(f: &mut File, b: &[u8]) -> Result<Vec<u8>> {
    let size = len(b);
    if size > MAX_META || b[7] & 4 != 0 {
        return Err(Error::Unsupported);
    }
    seek(f, b)?;
    let mut buf = vec![0; size as usize];
    f.read_exact(&mut buf)?;
    Ok(buf)
}
pub(super) fn seek(f: &mut File, b: &[u8]) -> Result<()> {
    let start = num(&b[8..]);
    if start
        .checked_add(len(b))
        .is_none_or(|v| v > f.metadata().map(|m| m.len()).unwrap_or(0))
    {
        return Err(Error::Changed);
    }
    f.seek(SeekFrom::Start(start))?;
    Ok(())
}
pub(super) fn finish(out: &mut File, mut h: Header, table: &[u8], xml: &[u8]) -> Result<()> {
    h[48..72].copy_from_slice(&Resource::plain(out, table)?.descriptor());
    h[72..96].copy_from_slice(&Resource::plain(out, xml)?.descriptor());
    h[96..148].fill(0);
    out.rewind()?;
    out.write_all(&h)?;
    out.rewind()?;
    Ok(())
}
pub(super) fn copy(
    f: &mut File,
    out: &mut File,
    b: &mut [u8],
    part: usize,
    p: &Progress,
) -> Result<()> {
    seek(f, b)?;
    let offset = out.stream_position()?;
    if offset + len(b) > MAX_BYTES * 2 {
        return Err(Error::Limit);
    }
    let mut src = f.take(len(b));
    let mut buf = [0; 65536];
    while src.limit() > 0 {
        p.check()?;
        let n = src.read(&mut buf)?;
        if n == 0 {
            return Err(Error::Changed);
        }
        out.write_all(&buf[..n])?;
    }
    b[8..16].copy_from_slice(&offset.to_le_bytes());
    b[24..26].copy_from_slice(&(part as u16).to_le_bytes());
    Ok(())
}
fn name(path: &Path, n: usize) -> Result<PathBuf> {
    if n == 1 {
        return Ok(path.to_owned());
    }
    let mut stem = path.file_stem().ok_or(Error::Unsupported)?.to_owned();
    stem.push(n.to_string());
    stem.push(".");
    stem.push(path.extension().ok_or(Error::Unsupported)?);
    Ok(path.with_file_name(stem))
}
pub(in crate::archive) fn first(path: &Path) -> Result<PathBuf> {
    let n = id(&header(&mut volumes::regular(path, 1)?)?);
    if n == 1 {
        return Ok(path.to_owned());
    }
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_suffix(&n.to_string()))
        .filter(|s| !s.is_empty())
        .ok_or(Error::Volume(n))?;
    let mut base = std::ffi::OsString::from(stem);
    base.push(".");
    base.push(path.extension().ok_or(Error::Unsupported)?);
    Ok(path.with_file_name(base))
}
pub(in crate::archive) fn split(
    f: &mut File,
    path: &Path,
    limit: u64,
    p: &Progress,
) -> Result<Vec<PathBuf>> {
    let mut h = header(f)?;
    let table = read(f, &h[48..])?;
    let xml = read(f, &h[72..])?;
    let overhead = (HEADER + xml.len()) as u64;
    let mut groups = vec![vec![]];
    let mut used = overhead;
    for b in table.as_chunks::<50>().0 {
        let cost = len(b) + 50;
        if used > overhead && used + cost > limit && b[7] & 2 == 0 {
            groups.push(vec![]);
            used = overhead;
        }
        used += cost;
        groups.last_mut().unwrap().extend_from_slice(b);
    }
    if groups.len() > volumes::MAX_PARTS {
        return Err(Error::Limit);
    }
    h[16] |= 8;
    h[42..44].copy_from_slice(&(groups.len() as u16).to_le_bytes());
    let mut pending = vec![];
    for (i, mut group) in groups.into_iter().enumerate() {
        let dest = name(path, i + 1)?;
        if dest.try_exists()? {
            return Err(Error::Exists);
        }
        let mut tmp = tempfile::NamedTempFile::new_in(volumes::parent(path))?;
        let out = tmp.as_file_mut();
        out.seek(SeekFrom::Start(HEADER as u64))?;
        for b in group.as_chunks_mut::<50>().0 {
            copy(f, out, b, i + 1, p)?;
        }
        h[40..42].copy_from_slice(&((i + 1) as u16).to_le_bytes());
        finish(out, h, &group, &xml)?;
        out.sync_all()?;
        pending.push((tmp.into_temp_path(), dest));
    }
    volumes::publish(pending, p)
}
pub(in crate::archive) fn join(path: &Path, p: &Progress) -> Result<(File, PathBuf, usize)> {
    let base = first(path)?;
    let selected = header(&mut volumes::regular(path, 1)?)?;
    let mut h = header(&mut volumes::regular(&base, 1)?)?;
    let n = count(&h);
    if count(&selected) != n || h[24..40] != selected[24..40] {
        return Err(Error::Volume(1));
    }
    if n == 1 {
        return Ok((File::open(&base)?, base, n));
    }
    let mut out = tempfile::tempfile()?;
    out.seek(SeekFrom::Start(HEADER as u64))?;
    let mut table = vec![];
    let mut xml = vec![];
    for part in 1..=n {
        p.check()?;
        let mut f = volumes::regular(&name(&base, part)?, part)?;
        let hh = header(&mut f).map_err(|_| Error::Volume(part))?;
        if id(&hh) != part || count(&hh) != n || hh[24..40] != h[24..40] || hh[18..24] != h[18..24]
        {
            return Err(Error::Volume(part));
        }
        if part == 1 {
            xml = read(&mut f, &hh[72..])?;
        }
        let mut data = read(&mut f, &hh[48..])?;
        if !data.len().is_multiple_of(50) || data.len() + table.len() > MAX_META as usize {
            return Err(Error::Volume(part));
        }
        for b in data.as_chunks_mut::<50>().0 {
            if b[7] & 1 != 0 {
                continue;
            }
            if b[7] & 16 != 0 || b[24..26] != (part as u16).to_le_bytes() {
                return Err(Error::Volume(part));
            }
            copy(&mut f, &mut out, b, 1, p)?;
            table.extend_from_slice(b);
        }
    }
    h[16] &= !8;
    h[42..44].copy_from_slice(&1u16.to_le_bytes());
    finish(&mut out, h, &table, &xml)?;
    Ok((out, base, n))
}
