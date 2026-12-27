//! WalkDir supplies preorder. A directory records its entire subtree size,
//! excluding itself. Resource forks share their data file's catalog record.
use super::*;
use std::collections::HashMap;

struct Directory<'a> {
    path: &'a str,
    index: u16,
    field: usize,
}

impl Directory<'_> {
    fn close(self, catalog: &mut [u8], count: u16) {
        let descendants = count - self.index;
        catalog[self.field..self.field + 2].copy_from_slice(&descendants.to_be_bytes());
    }
}

fn resources<'a>(entries: &'a [Entry], paths: &[PathBuf]) -> Result<HashMap<&'a str, usize>> {
    let files: HashMap<_, _> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| !e.dir)
        .map(|(i, e)| (e.name.as_str(), i))
        .collect();
    let mut forks = HashMap::new();
    for (&name, &i) in &files {
        let Some(base) = name.strip_suffix(".rsrc") else {
            continue;
        };
        let &data = files.get(base).ok_or(Error::CptFork)?;
        // A missing fork and a zero-length one have the same on-disk
        // representation. Don't silently discard either selected file.
        if base.ends_with(".rsrc")
            || paths[i].parent() != paths[data].parent()
            || entries[i].size == 0
            || entries[data].size == 0
        {
            return Err(Error::CptFork);
        }
        forks.insert(base, i);
    }
    Ok(forks)
}

pub(in crate::archive) fn write(
    out: &mut File,
    entries: &[Entry],
    paths: &[PathBuf],
    pair: bool,
    p: &Progress,
) -> Result<()> {
    if entries.len() != paths.len() {
        return Err(Error::Changed);
    }
    if entries.iter().map(|e| e.size).sum::<u64>() > LIMIT {
        return Err(Error::Limit);
    }
    let forks = if pair {
        resources(entries, paths)?
    } else {
        HashMap::new()
    };
    let records = u16::try_from(entries.len() - forks.len()).map_err(|_| Error::Limit)?;
    let mut catalog = records.to_be_bytes().to_vec();
    catalog.push(0);
    let mut stack: Vec<Directory<'_>> = Vec::new();
    let mut count = 0u16;
    let mut path_bytes = 0;
    out.write_all(&[1, 1, 0, 0, 0, 0, 0, 0])?;
    for (i, e) in entries.iter().enumerate() {
        p.check()?;
        if pair && !e.dir && e.name.ends_with(".rsrc") {
            continue;
        }
        path_bytes += e.name.len();
        if path_bytes > PATH_LIMIT {
            return Err(Error::Limit);
        }
        let (parent, leaf) = e.name.rsplit_once('/').unwrap_or(("", &e.name));
        while stack.last().is_some_and(|dir| dir.path != parent) {
            stack.pop().unwrap().close(&mut catalog, count);
        }
        if stack.is_empty() && !parent.is_empty() {
            return Err(Error::Changed);
        }
        let (name, _, bad) = MACINTOSH.encode(leaf);
        if bad || name.is_empty() || name.len() > 31 || macbinary::name(&name)? != leaf {
            return Err(Error::MacName(e.name.clone()));
        }
        count = count.checked_add(1).ok_or(Error::Limit)?;
        catalog.push(name.len() as u8 | if e.dir { 128 } else { 0 });
        catalog.extend_from_slice(&name);
        if e.dir {
            stack.push(Directory {
                path: &e.name,
                index: count,
                field: catalog.len(),
            });
            catalog.extend([0; 2]);
            continue;
        }
        let resource = forks.get(e.name.as_str()).copied();
        if e.size + resource.map_or(0, |j| entries[j].size) > FILE_LIMIT as u64 {
            return Err(Error::Limit);
        }
        let mut meta = [0; 45];
        meta[0] = 1;
        meta[1..5].copy_from_slice(&(out.stream_position()? as u32).to_be_bytes());
        meta[5..13].copy_from_slice(b"????????");
        let mut hash = crc32fast::Hasher::new();
        for (slot, index) in [resource, Some(i)].into_iter().enumerate() {
            let Some(j) = index else {
                continue;
            };
            p.check()?;
            let fork = &entries[j];
            let mut raw = vec![0; fork.size as usize];
            pack::input(&paths[j], fork, p)?.read_exact(&mut raw)?;
            hash.update(&raw);
            let encoded = codec::encode(&raw, p)?;
            if out.stream_position()? + encoded.len() as u64 > LIMIT {
                return Err(Error::Limit);
            }
            let at = 29 + slot * 4;
            meta[at..at + 4].copy_from_slice(&(fork.size as u32).to_be_bytes());
            meta[at + 8..at + 12].copy_from_slice(&(encoded.len() as u32).to_be_bytes());
            out.write_all(&encoded)?;
        }
        meta[23..27].copy_from_slice(&(!hash.finalize()).to_be_bytes());
        catalog.extend(meta);
    }
    if count != records {
        return Err(Error::Changed);
    }
    for dir in stack {
        dir.close(&mut catalog, count);
    }
    finish(out, &catalog)
}
