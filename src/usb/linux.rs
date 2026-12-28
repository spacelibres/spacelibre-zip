use super::{Device, reject};
use std::{
    fs::{self, File, OpenOptions},
    io,
    os::unix::{
        fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
        io::AsRawFd,
    },
    path::Path,
};

fn valid_id(name: &str) -> bool {
    name.strip_prefix("sd")
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase()))
}
fn text(p: impl AsRef<Path>) -> io::Result<String> {
    Ok(fs::read_to_string(p)?.trim().to_owned())
}
fn inspect(name: &str) -> io::Result<Device> {
    if !valid_id(name) {
        return Err(reject());
    }
    let sys = fs::canonicalize(Path::new("/sys/class/block").join(name))?;
    if text(sys.join("removable"))? != "1"
        || text(sys.join("ro"))? != "0"
        || text(sys.join("device/type"))? != "0"
        || text(sys.join("queue/logical_block_size"))? != "512"
        || sys.join("partition").try_exists()?
    {
        return Err(reject());
    }
    let usb = sys
        .ancestors()
        .find(|p| {
            p.join("idVendor").is_file()
                && p.join("idProduct").is_file()
                && fs::read_link(p.join("subsystem")).is_ok_and(|s| s.ends_with("bus/usb"))
        })
        .ok_or_else(reject)?;
    let mounts = text("/proc/self/mountinfo")?;
    let idle = |p: &Path| -> io::Result<()> {
        let dev = text(p.join("dev"))?;
        if fs::read_dir(p.join("holders"))?.next().is_some()
            || mounts
                .lines()
                .any(|s| s.split_whitespace().nth(2) == Some(&dev))
        {
            return Err(reject());
        }
        Ok(())
    };
    idle(&sys)?;
    for item in fs::read_dir(&sys)? {
        let p = item?.path();
        if p.is_dir() && p.join("partition").try_exists()? {
            idle(&p)?
        }
    }
    let count = text(sys.join("size"))?
        .parse::<u64>()
        .map_err(|_| reject())?;
    let seq = text(sys.join("diskseq"))?
        .parse::<u64>()
        .map_err(|_| reject())?;
    if seq == 0 {
        return Err(reject());
    }
    let model = text(sys.join("device/model"))?;
    Ok(Device {
        id: name.into(),
        model: format!(
            "{model} · {}",
            usb.file_name().ok_or_else(reject)?.to_string_lossy()
        ),
        size: count.checked_mul(512).ok_or_else(reject)?,
        identity: seq.to_string(),
    })
}
pub fn list() -> io::Result<Vec<Device>> {
    Ok(fs::read_dir("/sys/class/block")?
        .filter_map(|entry| inspect(entry.ok()?.file_name().to_str()?).ok())
        .collect())
}
pub struct Locked {
    pub disk: File,
}
pub fn lock(d: &Device) -> io::Result<Locked> {
    if inspect(&d.id)? != *d {
        return Err(reject());
    }
    let disk = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_EXCL | libc::O_NOFOLLOW | libc::O_DIRECT)
        .open(Path::new("/dev").join(&d.id))?;
    let meta = disk.metadata()?;
    if !meta.file_type().is_block_device() {
        return Err(reject());
    }
    let dev = format!("{}:{}", libc::major(meta.rdev()), libc::minor(meta.rdev()));
    let sys = Path::new("/sys/class/block").join(&d.id);
    if text(sys.join("dev"))? != dev {
        return Err(reject());
    }
    let get = |op: u32| -> io::Result<u64> {
        let mut value = 0u64;
        // SAFETY: BLKGETDISKSEQ and BLKGETSIZE64 both return one u64.
        if unsafe { libc::ioctl(disk.as_raw_fd(), op as _, &mut value) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(value)
    };
    if get(0x80081280)?.to_string() != d.identity
        || get(0x80081272)? != d.size
        || inspect(&d.id)? != *d
    {
        return Err(reject());
    }
    Ok(Locked { disk })
}
pub fn flush(disk: &File) -> io::Result<()> {
    disk.sync_all()
}

#[test]
fn reject_partitions_and_paths() {
    for s in [
        "sda1", "sd", "/dev/sda", "../sda", "nvme0n1", "loop0", "sda/",
    ] {
        assert!(!valid_id(s))
    }
    assert!(valid_id("sdaa"));
}
