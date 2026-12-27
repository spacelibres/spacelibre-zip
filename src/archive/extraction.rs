//! Extract into a private directory. Only publish after every stream passes.
use super::*;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutputStage {
    Prepare,
    Directory,
    Create,
    Write,
    Publish,
}

impl OutputStage {
    pub(super) fn error(self) -> impl Fn(io::Error) -> Error {
        move |e| Error::Output(self, e)
    }
}

pub(super) fn directory(path: &Path) -> Result<()> {
    fs::create_dir_all(path).map_err(OutputStage::Directory.error())
}

pub(super) fn file(p: &Progress, src: &mut dyn Read, path: &Path, size: u64) -> Result<()> {
    let mut out = File::create_new(path).map_err(OutputStage::Create.error())?;
    p.copy_with(src, &mut out, size, OutputStage::Write.error())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE)?;
    Ok(())
}

#[cfg(windows)]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    // Both names are siblings. Use a verbatim parent for long paths.
    let parent = fs::canonicalize(from.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let wide = |path: &Path| -> io::Result<Vec<u16>> {
        let path = parent.join(path.file_name().ok_or(io::ErrorKind::InvalidInput)?);
        let mut v: Vec<u16> = path.as_os_str().encode_wide().collect();
        if v.contains(&0) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        v.push(0);
        Ok(v)
    };
    let from = wide(from)?;
    let to = wide(to)?;
    // SAFETY: both strings are live, NUL terminated and have no embedded NUL.
    // No REPLACE_EXISTING or COPY_ALLOWED flags, even on a name collision.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)
}

fn occupied(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(Error::Output(OutputStage::Publish, e)),
    }
}

pub(super) fn publish(
    root: tempfile::TempDir,
    parent: &Path,
    base: &str,
    p: &Progress,
    mut wait: impl FnMut(Duration),
) -> Result<PathBuf> {
    // A handle opened without FILE_SHARE_DELETE can temporarily block a
    // directory move. Bound the delay across all names, never replay a write.
    let mut delays = [10, 20, 40, 80, 160].into_iter();
    for i in 0..10_000 {
        let dest = if i == 0 {
            parent.join(base)
        } else {
            parent.join(format!("{base} ({i})"))
        };
        loop {
            p.check()?;
            if occupied(&dest)? {
                break;
            }
            match move_new(root.path(), &dest) {
                Ok(()) => {
                    let _ = root.keep();
                    return Ok(dest);
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => break,
                Err(e) => {
                    if cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32 | 33)) {
                        if occupied(&dest)? {
                            break;
                        }
                        if let Some(ms) = delays.next() {
                            wait(Duration::from_millis(ms));
                            continue;
                        }
                    }
                    return Err(Error::Output(OutputStage::Publish, e));
                }
            }
        }
    }
    Err(Error::Exists)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_outputs_and_empty_directory_are_preserved() {
        let t = tempfile::tempdir().unwrap();
        let parent = t.path();
        let stage = tempfile::tempdir_in(parent).unwrap();
        fs::write(stage.path().join("ok"), b"new").unwrap();
        fs::create_dir(parent.join("out")).unwrap();
        fs::write(parent.join("out (1)"), b"old").unwrap();
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        assert!(move_new(stage.path(), &parent.join("out")).is_err());
        let out = publish(
            stage,
            parent,
            "out",
            &Progress::default(),
            std::thread::sleep,
        )
        .unwrap();
        assert_eq!(out, parent.join("out (2)"));
        assert_eq!(fs::read(out.join("ok")).unwrap(), b"new");
        assert_eq!(fs::read(parent.join("out (1)")).unwrap(), b"old");
        assert_eq!(fs::read_dir(parent.join("out")).unwrap().count(), 0);
    }

    #[test]
    fn errors_distinguish_output_from_bad_input() {
        let t = tempfile::tempdir().unwrap();
        let dst = t.path().join("file");
        fs::write(&dst, b"old").unwrap();
        let p = Progress::default();
        assert!(matches!(
            file(&p, &mut io::empty(), &dst, 0),
            Err(Error::Output(OutputStage::Create, _))
        ));
        assert!(matches!(
            directory(&dst),
            Err(Error::Output(OutputStage::Directory, _))
        ));
        assert_eq!(fs::read(dst).unwrap(), b"old");
        struct Full;
        impl Write for Full {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::Error::other("full"))
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        assert!(matches!(
            p.copy_with(&mut &b"x"[..], &mut Full, 1, OutputStage::Write.error()),
            Err(Error::Output(OutputStage::Write, _))
        ));
        assert!(matches!(
            p.copy_with(&mut io::empty(), &mut Full, 1, OutputStage::Write.error()),
            Err(Error::Changed)
        ));
    }

    #[cfg(windows)]
    fn hold(path: &Path) -> File {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .share_mode(3)
            .custom_flags(0x02000000)
            .open(path)
            .unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn transient_file_and_directory_handles() {
        for dir in [false, true] {
            let t = tempfile::tempdir().unwrap();
            let stage = tempfile::tempdir_in(t.path()).unwrap();
            let f = stage.path().join("entry");
            fs::write(&f, b"value").unwrap();
            let mut lock = Some(hold(if dir { stage.path() } else { &f }));
            let out = publish(stage, t.path(), "out", &Progress::default(), |_| {
                drop(lock.take());
                fs::create_dir_all(t.path().join("out")).unwrap();
            })
            .unwrap();
            assert!(lock.is_none());
            assert_eq!(out, t.path().join("out (1)"));
            assert_eq!(fs::read(out.join("entry")).unwrap(), b"value");
            assert_eq!(fs::read_dir(t.path().join("out")).unwrap().count(), 0);
        }
    }

    #[cfg(windows)]
    #[test]
    fn cancellation_and_timeout_during_publish() {
        for cancel in [true, false] {
            let t = tempfile::tempdir().unwrap();
            let stage = tempfile::tempdir_in(t.path()).unwrap();
            let p = Progress::default();
            let mut lock = Some(hold(stage.path()));
            let mut waits = Vec::new();
            let result = publish(stage, t.path(), "out", &p, |ms| {
                waits.push(ms.as_millis());
                if cancel {
                    drop(lock.take());
                    p.cancel.store(true, Relaxed);
                }
            });
            drop(lock);
            assert!(!t.path().join("out").exists());
            if cancel {
                assert!(matches!(result, Err(Error::Cancelled)));
                assert_eq!(waits, [10]);
                assert_eq!(fs::read_dir(t.path()).unwrap().count(), 0);
            } else {
                assert!(matches!(
                    result,
                    Err(Error::Output(OutputStage::Publish, _))
                ));
                assert_eq!(waits, [10, 20, 40, 80, 160]);
            }
        }
    }
}
