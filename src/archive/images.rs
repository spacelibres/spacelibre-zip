//! Filesystem images are enumerated without mounting them. No device or link
//! is ever created on the host, even when the source is a system image.
use super::{
    extended::{Mode, other},
    *,
};
use atlas_cramfs::build::{Data, Node};
use atlas_fs_core::io::{block::BlockSource, file::FileSource};
use disk_core::{entry::EntryType, filesystem::Filesystem};
use fs_squashfs::{
    cramfs::CramfsFilesystem,
    squashfs::SquashfsFilesystem,
    squashfs_write::{BuildKind, BuildNode, FileContent, write_squashfs},
};
use std::{
    collections::HashMap,
    io::{Seek, SeekFrom},
    sync::{Arc, Mutex},
};

pub(super) struct Source(Mutex<File>, u64);
impl Source {
    pub fn new(file: File) -> Result<Self> {
        let len = file.metadata()?.len();
        Ok(Self(Mutex::new(file), len))
    }
}
impl BlockSource for Source {
    fn len(&self) -> u64 {
        self.1
    }
    fn sector_size(&self) -> u32 {
        512
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> atlas_fs_core::error::Result<()> {
        use atlas_fs_core::error::{Error, IoContext};
        atlas_fs_core::io::block::check_range(offset, buf.len(), self.len())?;
        let mut file = self
            .0
            .lock()
            .map_err(|_| Error::Unsupported("busy".into()))?;
        file.seek(SeekFrom::Start(offset))
            .and_then(|_| file.read_exact(buf))
            .map_err(|e| {
                Error::io(
                    IoContext::Read {
                        offset,
                        len: buf.len() as u64,
                    },
                    e,
                )
            })
    }
}

// Adapt decoders that push to Write to the same checked extraction path used
// for archives. Bound output before writing to the temporary file.
struct Stage<'a> {
    tmp: File,
    remaining: u64,
    progress: &'a Progress,
    digest: Option<sha1::Sha1>,
}
impl Write for Stage<'_> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        if self.progress.cancel.load(Relaxed) || b.len() as u64 > self.remaining {
            return Err(io::Error::other("Cancelled or invalid member size"));
        }
        self.tmp.write_all(b)?;
        self.remaining -= b.len() as u64;
        if let Some(h) = &mut self.digest {
            digest::Digest::update(h, b);
        }
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.tmp.flush()
    }
}
pub(super) fn member(
    mode: &mut Mode<'_>,
    e: Entry,
    p: &Progress,
    sha: Option<[u8; 20]>,
    extract: impl FnOnce(&mut dyn Write) -> Result<u64>,
) -> Result<()> {
    p.check()?;
    if e.dir || !mode.wants(&e.name)? {
        return mode.entry(e, &mut io::empty());
    }
    if e.size > MAX_BYTES {
        return Err(Error::Limit);
    }
    let mut stage = Stage {
        tmp: tempfile::tempfile()?,
        remaining: e.size,
        progress: p,
        digest: sha.map(|_| Default::default()),
    };
    let result = extract(&mut stage);
    p.check()?;
    if result? != e.size || stage.remaining != 0 {
        return Err(Error::Changed);
    }
    if let (Some(hash), Some(want)) = (stage.digest, sha)
        && digest::Digest::finalize(hash)[..] != want
    {
        return Err(Error::Changed);
    }
    stage.tmp.rewind()?;
    mode.entry(e, &mut stage.tmp)
}

pub(super) fn visit(file: File, kind: Kind, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    let mut fs: Box<dyn Filesystem> = match kind {
        Kind::Squash => Box::new(SquashfsFilesystem::open(BufReader::new(file), 0).map_err(other)?),
        Kind::Cram => {
            let image =
                atlas_cramfs::mount(Arc::new(Source::new(file.try_clone()?)?)).map_err(other)?;
            if image.flags().0 & atlas_cramfs::Flags::VERSION_2 != 0
                && !image.verify_crc().map_err(other)?
            {
                return Err(Error::Changed);
            }
            Box::new(CramfsFilesystem::open(BufReader::new(file), 0).map_err(other)?)
        }
        _ => return Err(Error::Unsupported),
    };
    let mut dirs = vec![(fs.root().map_err(other)?, String::new())];

    let mut count = 0;
    while let Some((dir, prefix)) = dirs.pop() {
        p.check()?;

        for item in fs.list_directory(&dir).map_err(other)? {
            count += 1;
            if count > MAX_FILES {
                return Err(Error::Limit);
            }
            if item.name.contains(['/', '\\']) || item.name == "." || item.name.is_empty() {
                return Err(Error::Unsafe(item.name));
            }
            let name = portable(&format!("{prefix}{}", item.name))?;
            let dir = match item.entry_type {
                EntryType::Directory => true,
                EntryType::File => false,
                _ => return Err(Error::Unsafe(name)),
            };
            let e = Entry {
                name: name.clone(),
                size: if dir { 0 } else { item.size },
                dir,
                packed: None,
                encrypted: false,
            };
            member(mode, e, p, None, |w| {
                fs.write_file_to(&item, w).map_err(other)
            })?;
            if dir {
                dirs.push((item, format!("{name}/")));
            }
        }
    }
    Ok(())
}

// WalkDir already checked every input. Keep exactly that snapshot, including
// empty directories, without traversing the host filesystem a second time.
pub(super) struct Tree<'a> {
    pub entries: &'a [Entry],
    pub paths: &'a [PathBuf],
    pub children: HashMap<&'a str, Vec<usize>>,
}
impl<'a> Tree<'a> {
    pub fn new(entries: &'a [Entry], paths: &'a [PathBuf]) -> Self {
        let mut children: HashMap<&str, Vec<usize>> = HashMap::new();
        for (i, e) in entries.iter().enumerate() {
            let parent = e.name.rsplit_once('/').map_or("", |v| v.0);
            children.entry(parent).or_default().push(i);
        }
        Self {
            entries,
            paths,
            children,
        }
    }
    fn squash(&self, path: &str, p: &Progress) -> Result<BuildNode> {
        let mut children = vec![];
        for &i in self.children.get(path).into_iter().flatten() {
            p.check()?;
            let e = &self.entries[i];
            children.push(if e.dir {
                self.squash(&e.name, p)?
            } else {
                let mut node = BuildNode::file(base(&e.name), 0o644, vec![]);
                node.kind = BuildKind::File(FileContent::HostFile {
                    path: self.paths[i].clone(),
                    len: e.size,
                });
                node
            });
        }
        Ok(BuildNode::dir(base(path), 0o755, children))
    }
    fn cram(&self, path: &str, p: &Progress) -> Result<Node> {
        let mut children = vec![];
        for &i in self.children.get(path).into_iter().flatten() {
            p.check()?;
            let e = &self.entries[i];
            if base(&e.name).len() > atlas_cramfs::MAX_NAME_LEN
                || e.size > atlas_cramfs::MAX_FILE_SIZE
            {
                return Err(Error::Limit);
            }
            children.push(if e.dir {
                self.cram(&e.name, p)?
            } else {
                let source = FileSource::open(&self.paths[i]).map_err(other)?;
                if source.len() != e.size {
                    return Err(Error::Changed);
                }
                Node::file(base(&e.name), 0o644, Data::Source(Arc::new(source)))
            });
        }
        Ok(Node::dir(base(path), 0o755, children))
    }
}
pub(super) fn base(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}
pub(super) fn write(
    out: &mut File,
    kind: Kind,
    entries: &[Entry],
    paths: &[PathBuf],
    p: &Progress,
) -> Result<()> {
    let tree = Tree::new(entries, paths);
    match kind {
        Kind::Squash => {
            write_squashfs(out, &tree.squash("", p)?, &Default::default()).map_err(other)?;
        }
        Kind::Cram => atlas_cramfs::build::encode(&tree.cram("", p)?, &Default::default(), out)
            .map_err(other)?,
        Kind::Wim | Kind::Swm | Kind::Esd => return wim::write(out, &tree, p, kind == Kind::Esd),
        _ => return Err(Error::Unsupported),
    }
    p.bytes.store(p.total.load(Relaxed), Relaxed);
    p.check()
}
