//! ZPAQ 2.06 journaling (JIDAC). The selected complete state is reconstructed
//! from the transaction headers, data blocks, fragment tables and indexes.
use super::*;
mod writer;
use std::collections::{BTreeMap, VecDeque};
use std::io::SeekFrom;
pub(in crate::archive) use writer::write;

const MAX_FRAGS: usize = 1 << 20;
struct Bits<'a> {
    src: &'a [u8],
    pos: usize,
}
impl Bits<'_> {
    fn get(&mut self, n: usize) -> Result<usize> {
        if self.pos + n > self.src.len() * 8 {
            return Err(Error::Changed);
        }
        let mut value = 0;
        for shift in 0..n {
            value |= usize::from((self.src[self.pos / 8] >> (self.pos % 8)) & 1) << shift;
            self.pos += 1;
        }
        Ok(value)
    }
    fn gamma(&mut self) -> Result<usize> {
        let mut n = 1;
        while self.get(1)? != 0 {
            n = n * 2 + self.get(1)?;
            if n > LIMIT {
                return Err(Error::Limit);
            }
        }
        Ok(n)
    }
}

// Exact identification of the 302-byte, rb=0 PCOMP emitted by zpaq 7.15.
// Decode its format in Rust. Never interpret a supplied ZPAQL program.
pub(super) fn lz77(raw: &[u8], p: &Progress) -> Result<Vec<u8>> {
    if raw.get(1..3) != Some(&[46, 1])
        || raw.len() < 305
        || sha2::Sha256::digest(&raw[3..305]).as_slice()
            != [
                0x8d, 0xdc, 0x40, 0xfe, 0x95, 0x1a, 0x05, 0x45, 0xc0, 0xc5, 0x99, 0x62, 0x28, 0x79,
                0x94, 0x98, 0x5c, 0xf5, 0x8b, 0x60, 0x8d, 0xc7, 0xde, 0x3b, 0x53, 0xb9, 0xc1, 0xc3,
                0x93, 0x99, 0x40, 0x37,
            ]
    {
        return Err(Error::Unsupported);
    }
    let mut bits = Bits {
        src: &raw[305..],
        pos: 0,
    };
    let mut out = vec![0];
    let end = bits.src.len() * 8;
    while end - bits.pos >= 8 {
        p.check()?;
        let mode = bits.get(2)?;
        if mode == 0 {
            let len = bits.gamma()?;
            if len > LIMIT + 1 - out.len() {
                return Err(Error::Limit);
            }
            for i in 0..len {
                if i % 65536 == 0 {
                    p.check()?
                }
                out.push(bits.get(8)? as u8);
            }
        } else {
            let width = (mode - 1) * 8 + bits.get(3)?;
            let len = bits.gamma()? * 4 + bits.get(2)?;
            let distance = (1 << width) + bits.get(width)?;
            if distance >= out.len() || len > LIMIT + 1 - out.len() {
                return Err(Error::Changed);
            }
            for i in 0..len {
                if i % 65536 == 0 {
                    p.check()?
                }
                out.push(out[out.len() - distance])
            }
        }
    }
    if bits.get(end - bits.pos)? != 0 {
        return Err(Error::Changed);
    }
    Ok(out)
}

fn take<'a>(s: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    s.split_off(..n).ok_or(Error::Changed)
}
fn u32le(s: &mut &[u8]) -> Result<u32> {
    Ok(u32::from_le_bytes(take(s, 4)?.try_into().unwrap()))
}
fn u64le(s: &mut &[u8]) -> Result<u64> {
    Ok(u64::from_le_bytes(take(s, 8)?.try_into().unwrap()))
}
fn number(b: &[u8]) -> Result<u64> {
    if !b.iter().all(u8::is_ascii_digit) {
        return Err(Error::Changed);
    }
    Ok(b.iter().fold(0, |a, b| a * 10 + (b - b'0') as u64))
}
struct Fragment {
    offset: u64,
    len: u32,
    hash: [u8; 20],
}
#[derive(Clone)]
struct Record {
    size: u64,
    ids: Vec<u32>,
}
pub(super) struct Journal {
    history: Vec<u64>,
    spool: File,
    fragments: Vec<Fragment>,
    files: BTreeMap<String, Record>,
    date: u64,
    data_size: u64,
    index_budget: usize,
}
impl Journal {
    fn new() -> Result<Self> {
        Ok(Self {
            spool: tempfile::tempfile()?,
            history: Vec::new(),
            fragments: vec![],
            files: BTreeMap::new(),
            date: 0,
            data_size: 0,
            index_budget: LIMIT,
        })
    }
    fn add_data(&mut self, b: &[u8], id: usize) -> Result<usize> {
        if b.len() < 8 || id != self.fragments.len() + 1 {
            return Err(Error::Changed);
        }
        let mut tail = &b[b.len() - 8..];
        let first = u32le(&mut tail)? as usize;
        let count = u32le(&mut tail)? as usize;
        if (first != 0 && first != id)
            || count == 0
            || count > MAX_FRAGS - self.fragments.len()
            || count > (b.len() - 8) / 4
        {
            return Err(Error::Changed);
        }
        let (mut payload, mut sizes) = b.split_at(b.len() - 8 - 4 * count);
        for _ in 0..count {
            let len = u32le(&mut sizes)?;
            let fragment = take(&mut payload, len as usize)?;
            self.fragments.push(Fragment {
                offset: self.data_size,
                len,
                hash: Sha1::digest(fragment).into(),
            });
            self.data_size += u64::from(len);
            if self.data_size > MAX_BYTES {
                return Err(Error::Limit);
            }
            self.spool.write_all(fragment)?;
        }
        if !payload.is_empty() {
            return Err(Error::Changed);
        }
        Ok(count)
    }
    fn index(&mut self, mut b: &[u8]) -> Result<()> {
        while !b.is_empty() {
            let date = u64le(&mut b)?;
            let n = b.iter().position(|&c| c == 0).ok_or(Error::Changed)?;
            if n > 65535 {
                return Err(Error::Limit);
            }
            let raw =
                std::str::from_utf8(&take(&mut b, n + 1)?[..n]).map_err(|_| Error::Changed)?;
            let dir = raw.ends_with('/');
            let mut name = portable(raw.trim_end_matches('/'))?;
            if dir {
                name.push('/')
            }
            if date == 0 {
                self.files.remove(&name);
                continue;
            }
            let attr = u32le(&mut b)? as usize;
            if attr > 65535 {
                return Err(Error::Limit);
            }
            take(&mut b, attr)?;
            let count = u32le(&mut b)? as usize;
            if count > b.len() / 4 || dir && count != 0 {
                return Err(Error::Changed);
            }
            let mut ids = Vec::with_capacity(count);
            let mut size = 0;
            for _ in 0..count {
                let id = u32le(&mut b)?;
                let frag = self
                    .fragments
                    .get(id.checked_sub(1).ok_or(Error::Changed)? as usize)
                    .ok_or(Error::Changed)?;
                size += u64::from(frag.len);
                if size > MAX_BYTES {
                    return Err(Error::Limit);
                }
                ids.push(id);
            }
            self.files.insert(name, Record { size, ids });
            if self.files.len() > MAX_FILES {
                return Err(Error::Limit);
            }
        }
        Ok(())
    }
    pub(super) fn emit(
        mut self,
        mode: &mut Mode<'_>,
        p: &Progress,
        snapshot: Option<usize>,
    ) -> Result<()> {
        if let Mode::List(index) = mode {
            index.data.snapshot = Some(snapshot.unwrap_or(self.history.len()));
            index.data.history = self.history;
        }
        for (key, record) in self.files {
            p.check()?;
            let dir = key.ends_with('/');
            let name = key.trim_end_matches('/').to_owned();
            let e = Entry {
                name,
                dir,
                size: record.size,
                packed: None,
                encrypted: false,
            };
            if !dir && mode.wants(&e.name)? {
                let mut r = Sequence {
                    src: &mut self.spool,
                    fragments: &self.fragments,
                    ids: record.ids.into_iter(),
                    left: 0,
                };
                mode.entry(e, &mut r)?;
            } else {
                mode.entry(e, &mut io::empty())?;
            }
        }
        Ok(())
    }
}
struct Sequence<'a> {
    src: &'a mut File,
    fragments: &'a [Fragment],
    ids: std::vec::IntoIter<u32>,
    left: usize,
}
impl Read for Sequence<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        while self.left == 0 {
            let Some(id) = self.ids.next() else {
                return Ok(0);
            };
            let f = &self.fragments[id as usize - 1];
            self.src.seek(SeekFrom::Start(f.offset))?;
            self.left = f.len as usize;
        }
        let n = b.len().min(self.left);
        self.src.read_exact(&mut b[..n])?;
        self.left -= n;
        Ok(n)
    }
}

pub(super) fn parse(
    mut part: Block,
    src: &mut BufReader<File>,
    p: &Progress,
    snapshot: Option<usize>,
) -> Result<Journal> {
    let mut j = Journal::new()?;
    let mut saved = None;
    let mut pending = VecDeque::<(usize, usize, u64)>::new();
    let mut data_left = 0u64;
    let mut indexed = false;
    let mut index_id = 0;
    loop {
        let name = part.name.as_bytes();
        if !part.journal || name.len() != 28 || !name.starts_with(b"jDC") {
            return Err(Error::Unsupported);
        }
        let date = number(&name[3..17])?;
        let id = number(&name[18..])? as usize;
        if date < 19000000000000 || id == 0 || (name[17] != b'c' && date != j.date) {
            return Err(Error::Changed);
        }
        let mut b = &part.data[1..];
        match name[17] {
            b'c' => {
                if j.date != 0 && !indexed
                    || !pending.is_empty()
                    || data_left != 0
                    || id != j.fragments.len() + 1
                    || b.len() != 8
                    || date < j.date
                {
                    return Err(Error::Changed);
                }
                data_left = u64le(&mut b)?;
                if data_left > MAX_BYTES + (512 << 20) {
                    return Err(Error::Changed);
                }
                if j.history.len() >= MAX_FILES {
                    return Err(Error::Limit);
                }
                // Retain only the requested index. Validate later transactions too,
                // without duplicating fragment data or keeping all prior trees.
                if snapshot == Some(j.history.len()) {
                    saved = Some(j.files.clone());
                }
                j.history.push(date);
                j.date = date;
                indexed = false;
                index_id = 0;
            }
            b'd' if data_left > 0 => {
                data_left = data_left.checked_sub(part.packed).ok_or(Error::Changed)?;
                let count = j.add_data(b, id)?;
                pending.push_back((id, count, part.packed))
            }
            b'h' if data_left == 0 => {
                let (start, count, packed) = pending.pop_front().ok_or(Error::Changed)?;
                if id != start || u32le(&mut b)? as u64 != packed || b.len() != count * 24 {
                    return Err(Error::Changed);
                }
                for f in &j.fragments[start - 1..start - 1 + count] {
                    if take(&mut b, 20)? != f.hash || u32le(&mut b)? != f.len {
                        return Err(Error::Changed);
                    }
                }
            }
            b'i' if data_left == 0 && pending.is_empty() && !b.is_empty() => {
                index_id += 1;
                if id != index_id {
                    return Err(Error::Changed);
                }
                j.index_budget = j.index_budget.checked_sub(b.len()).ok_or(Error::Limit)?;
                j.index(b)?;
                indexed = true;
            }
            _ => return Err(Error::Changed),
        }
        if src.fill_buf()?.is_empty() {
            break;
        }
        drop(part);
        part = block(src, p)?;
    }
    if !indexed || !pending.is_empty() || data_left != 0 {
        return Err(Error::Changed);
    }
    if snapshot.is_some_and(|v| v == 0 || v > j.history.len()) {
        return Err(Error::Unsupported);
    }
    if let Some(files) = saved {
        j.files = files;
    }
    Ok(j)
}
