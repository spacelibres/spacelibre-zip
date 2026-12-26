use super::*;
use std::collections::HashMap;

fn put(
    dst: &mut File,
    date: u64,
    kind: char,
    id: usize,
    bytes: &[u8],
    p: &Progress,
) -> Result<u32> {
    let start = dst.stream_position()?;
    let packed = if kind == 'd' { encode(bytes, p)? } else { None };
    let (level, desc) = if packed.is_some() { (1, CM) } else { (2, RAW) };
    dst.write_all(TAG)?;
    dst.write_all(&[level, 1, desc.len() as u8, 0])?;
    dst.write_all(desc)?;
    write!(
        dst,
        "\x01jDC{date:014}{kind}{id:010}\0{} jDC\x01\0\0",
        bytes.len()
    )?;
    if let Some(data) = packed {
        dst.write_all(&data)?
    } else {
        dst.write_all(&((bytes.len() + 1) as u32).to_be_bytes())?;
        dst.write_all(&[0])?;
        dst.write_all(bytes)?;
    }
    dst.write_all(&[0, 0, 0, 0, 253])?;
    dst.write_all(&Sha1::digest(bytes))?;
    dst.write_all(&[255])?;
    u32::try_from(dst.stream_position()? - start).map_err(|_| Error::Limit)
}
fn timestamp(t: time::OffsetDateTime) -> u64 {
    t.year() as u64 * 10_000_000_000
        + t.month() as u64 * 100_000_000
        + t.day() as u64 * 1_000_000
        + t.hour() as u64 * 10_000
        + t.minute() as u64 * 100
        + t.second() as u64
}

// New output only. Append a complete snapshot to a verified private copy.
// Verify bytes before deduplicating, even when the standard SHA-1 IDs match.
pub(in crate::archive) fn write(
    dst: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    previous: Option<&Path>,
    p: &Progress,
) -> Result<()> {
    let mut j = if let Some(path) = previous {
        let mut f = volumes::regular(path, 1)?;
        if f.metadata()?.len() > MAX_BYTES + (512 << 20) {
            return Err(Error::Limit);
        }
        volumes::transfer(&mut f, dst, p)?;
        dst.rewind()?;
        let mut src = BufReader::new(dst.try_clone()?);
        let first = block(&mut src, p)?;
        let old = parse(first, &mut src, p, None)?;
        if old.history.len() >= MAX_FILES {
            return Err(Error::Limit);
        }
        dst.seek(SeekFrom::End(0))?;
        old
    } else {
        Journal::new()?
    };
    let now = time::OffsetDateTime::now_utc();
    let date = if timestamp(now) <= j.date {
        // Multiple backups may finish in the same second. Advance the
        // previous transaction, including at midnight and month boundaries.
        let d = j.date;
        let pair = |div| ((d / div) % 100u64) as u8;
        let month = time::Month::try_from(pair(100_000_000)).map_err(|_| Error::Changed)?;
        let prior =
            time::Date::from_calendar_date((d / 10_000_000_000) as i32, month, pair(1_000_000))
                .and_then(|date| date.with_hms(pair(10_000), pair(100), pair(1)))
                .map_err(|_| Error::Changed)?;
        timestamp(
            prior
                .assume_utc()
                .checked_add(time::Duration::seconds(1))
                .ok_or(Error::Limit)?,
        )
    } else {
        timestamp(now)
    };
    if date <= j.date || date > 99991231235959 {
        return Err(Error::Changed);
    }
    let first = j.fragments.len() + 1;
    let at = dst.stream_position()?;
    put(dst, date, 'c', first, &[0; 8], p)?;
    let start = dst.stream_position()?;
    let mut ids: HashMap<_, _> = j
        .fragments
        .iter()
        .enumerate()
        .map(|(i, f)| ((f.hash, f.len), i))
        .collect();
    let mut tables = vec![];
    let mut index = Vec::new();
    for (e, path) in entries.iter().zip(paths) {
        p.check()?;
        let mut name = e.name.clone();
        if e.dir {
            name.push('/')
        }
        if name.len() > 65535 {
            return Err(Error::Limit);
        }
        j.files.remove(&name);
        index.extend(date.to_le_bytes());
        index.extend(name.as_bytes());
        index.extend([0; 5]); // NUL and zero attribute bytes
        const SIZE: u64 = 1 << 20;
        index.extend((e.size.div_ceil(SIZE) as u32).to_le_bytes());
        if index.len() > j.index_budget {
            return Err(Error::Limit);
        }
        if e.dir {
            continue;
        }
        let mut src = pack::input(path, e, p)?;
        let mut left = e.size;
        while left != 0 {
            p.check()?;
            let len = left.min(SIZE) as u32;
            let mut buf = vec![0; len as usize];
            src.read_exact(&mut buf)?;
            left -= u64::from(len);
            let hash: [u8; 20] = Sha1::digest(&buf).into();
            let key = (hash, len);
            let mut found = ids.get(&key).copied();
            if let Some(i) = found {
                j.spool.seek(SeekFrom::Start(j.fragments[i].offset))?;
                let mut cmp = vec![0; len as usize];
                j.spool.read_exact(&mut cmp)?;
                if cmp != buf {
                    found = None;
                }
            }
            let id = if let Some(i) = found {
                i + 1
            } else {
                let i = j.fragments.len();
                j.spool.seek(SeekFrom::End(0))?;
                buf.extend(len.to_le_bytes());
                buf.extend(0u32.to_le_bytes());
                buf.extend(1u32.to_le_bytes());
                j.add_data(&buf, i + 1)?;
                ids.insert(key, i);
                let packed = put(dst, date, 'd', i + 1, &buf, p)?;
                tables.push(packed);
                i + 1
            };
            index.extend((id as u32).to_le_bytes());
        }
    }
    for old in j.files.keys() {
        index.extend([0; 8]);
        index.extend(old.as_bytes());
        index.push(0);
        if index.len() > j.index_budget {
            return Err(Error::Limit);
        }
    }
    if index.len() > j.index_budget {
        return Err(Error::Limit);
    }
    let end = dst.stream_position()?;
    dst.seek(SeekFrom::Start(at))?;
    put(dst, date, 'c', first, &(end - start).to_le_bytes(), p)?;
    dst.seek(SeekFrom::Start(end))?;
    for (i, packed) in tables.into_iter().enumerate() {
        p.check()?;
        let f = &j.fragments[first - 1 + i];
        let mut h = packed.to_le_bytes().to_vec();
        h.extend(f.hash);
        h.extend(f.len.to_le_bytes());
        put(dst, date, 'h', first + i, &h, p)?;
    }
    put(dst, date, 'i', 1, &index, p)?;
    Ok(())
}
