//! Desktop only. A path or a command line can request a picker, never a write.
use crate::archive::{Error, Progress, optical};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read, Seek, Write},
    path::Path,
    sync::atomic::Ordering::Relaxed,
};
mod picker;
#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "mac.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;
#[cfg(test)]
mod tests;
pub use picker::{Picker, Text};
#[cfg(windows)]
pub use platform::elevate;

type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug, Eq, PartialEq)]
struct Device {
    id: String,
    model: String,
    size: u64,
    // Platform-specific identity, independent of the displayed name.
    identity: String,
}
fn reject() -> io::Error {
    io::Error::other("USB: device or layout changed")
}
fn eligible(d: &Device, len: u64) -> bool {
    len > 0
        && len.is_multiple_of(512)
        && d.size >= len
        && d.size.is_multiple_of(512)
        && !d.identity.is_empty()
        && !d.id.is_empty()
}
struct Source {
    file: File,
    len: u64,
    modified: std::time::SystemTime,
}
impl Source {
    fn open(path: &Path) -> Result<Self> {
        if !path.symlink_metadata()?.is_file() {
            return Err(Error::Unsupported);
        }
        let mut file = std::fs::OpenOptions::new();
        file.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            file.share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ);
        }
        let mut file = file.open(path)?;
        let meta = file.metadata()?;
        if optical::probe(&mut file) != Some(optical::Image::Hybrid) {
            return Err(Error::Unsupported);
        }
        Ok(Self {
            len: meta.len(),
            modified: meta.modified()?,
            file,
        })
    }
    fn check(&mut self) -> Result<()> {
        let meta = self.file.metadata()?;
        if self.len != meta.len()
            || self.modified != meta.modified()?
            || optical::probe(&mut self.file) != Some(optical::Image::Hybrid)
        {
            return Err(Error::Changed);
        }
        self.file.rewind()?;
        Ok(())
    }
}

fn confirm(device: &Device, typed: &str, len: u64) -> bool {
    eligible(device, len) && typed == device.id
}
fn write(mut source: Source, device: Device, typed: &str, p: &Progress) -> Result<()> {
    if !confirm(&device, typed, source.len) {
        return Err(Error::Changed);
    }
    source.check()?;
    check_cancel(p)?;
    // The backend rechecks identity on the opened disk, and retains exclusive
    // access through the flush and full readback. No user-supplied device path.
    let mut target = platform::lock(&device)?;
    source.check()?;
    transfer(
        &mut source.file,
        &mut target.disk,
        source.len,
        p,
        platform::flush,
    )?;
    source.check()
}
fn check_cancel(p: &Progress) -> Result<()> {
    if p.cancel.load(Relaxed) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

const CHUNK: usize = 1024 * 1024;
fn transfer(
    source: &mut impl Read,
    disk: &mut File,
    len: u64,
    p: &Progress,
    flush: impl FnOnce(&File) -> io::Result<()>,
) -> Result<()> {
    if len == 0 || !len.is_multiple_of(512) {
        return Err(Error::Changed);
    }
    p.total
        .store(len.checked_mul(2).ok_or(Error::Limit)?, Relaxed);
    let mut storage = vec![0u8; CHUNK + 4095];
    let start = storage.as_ptr().align_offset(4096);
    let buf = &mut storage[start..start + CHUNK];
    disk.rewind()?;
    let mut expected = Sha256::new();
    let mut remaining = len;
    while remaining > 0 {
        check_cancel(p)?;
        let block = &mut buf[..remaining.min(CHUNK as u64) as usize];
        source.read_exact(block)?;
        expected.update(&*block);
        check_cancel(p)?;
        disk.write_all(block)?;
        remaining -= block.len() as u64;
        p.bytes.store(len - remaining, Relaxed);
    }
    flush(disk)?;
    disk.rewind()?;
    let mut actual = Sha256::new();
    remaining = len;
    while remaining > 0 {
        check_cancel(p)?;
        let block = &mut buf[..remaining.min(CHUNK as u64) as usize];
        disk.read_exact(block)?;
        actual.update(&*block);
        remaining -= block.len() as u64;
        p.bytes.store(2 * len - remaining, Relaxed);
    }
    if actual.finalize() != expected.finalize() {
        return Err(Error::Changed);
    }
    Ok(())
}
