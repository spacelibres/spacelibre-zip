use super::{Device, reject};
use core_foundation_sys::{
    base::{CFGetTypeID, CFRelease, CFTypeRef},
    dictionary::{CFDictionaryGetValue, CFDictionaryRef},
    number::*,
    string::*,
};
use std::path::Path;
use std::{
    ffi::{CStr, CString},
    fs::{self, File, OpenOptions},
    io,
    os::unix::{
        fs::{FileTypeExt, OpenOptionsExt},
        io::AsRawFd,
    },
    ptr::null,
};

#[link(name = "DiskArbitration", kind = "framework")]
unsafe extern "C" {
    fn DASessionCreate(alloc: CFTypeRef) -> CFTypeRef;
    fn DADiskCreateFromBSDName(
        alloc: CFTypeRef,
        session: CFTypeRef,
        name: *const libc::c_char,
    ) -> CFTypeRef;
    fn DADiskCopyDescription(disk: CFTypeRef) -> CFDictionaryRef;
    fn DADiskCopyIOMedia(disk: CFTypeRef) -> u32;
    static kDADiskDescriptionMediaWholeKey: CFStringRef;
    static kDADiskDescriptionMediaContentKey: CFStringRef;
    static kDADiskDescriptionMediaRemovableKey: CFStringRef;
    static kDADiskDescriptionMediaWritableKey: CFStringRef;
    static kDADiskDescriptionMediaBlockSizeKey: CFStringRef;
    static kDADiskDescriptionMediaSizeKey: CFStringRef;
    static kDADiskDescriptionDeviceInternalKey: CFStringRef;
    static kDADiskDescriptionDeviceProtocolKey: CFStringRef;
    static kDADiskDescriptionDeviceModelKey: CFStringRef;
}
#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IORegistryEntryGetRegistryEntryID(entry: u32, id: *mut u64) -> i32;
    fn IOObjectRelease(entry: u32) -> i32;
}
struct Owned(CFTypeRef);
impl Owned {
    fn new(p: CFTypeRef) -> io::Result<Self> {
        if p.is_null() {
            return Err(reject());
        }
        Ok(Self(p))
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: only non-null create/copy results are owned.
        unsafe { CFRelease(self.0) }
    }
}

fn valid_id(id: &str) -> bool {
    id.strip_prefix("disk")
        .is_some_and(|s| s.parse::<u32>().is_ok_and(|n| n > 0 && n.to_string() == s))
}
fn unmounted(id: &str) -> io::Result<()> {
    // SAFETY: getfsstat fills at most the supplied buffer. Fail closed on
    // overflow, including changes to the mount table while taking a snapshot.
    unsafe {
        let mut entries: Vec<libc::statfs> = Vec::with_capacity(1024);
        let n = libc::getfsstat(
            entries.as_mut_ptr(),
            (entries.capacity() * size_of::<libc::statfs>()) as i32,
            libc::MNT_NOWAIT,
        );
        if n < 1 || n as usize >= entries.capacity() {
            return Err(reject());
        }
        entries.set_len(n as usize);
        let device = format!("/dev/{id}");
        for e in entries {
            let p = CStr::from_ptr(e.f_mntfromname.as_ptr()).to_bytes();
            if p == device.as_bytes() || p.starts_with(format!("{device}s").as_bytes()) {
                return Err(reject());
            }
        }
    }
    Ok(())
}

fn inspect(id: &str) -> io::Result<Device> {
    if !valid_id(id) {
        return Err(reject());
    }
    let name = CString::new(id).map_err(|_| reject())?;
    // SAFETY: all borrowed dictionary values stay within the owning CF
    // objects' lifetimes. Validate the property types before conversion.
    unsafe {
        let session = Owned::new(DASessionCreate(null()))?;
        let disk = Owned::new(DADiskCreateFromBSDName(null(), session.0, name.as_ptr()))?;
        let dict = Owned::new(DADiskCopyDescription(disk.0).cast())?;
        let prop = |key: CFStringRef| CFDictionaryGetValue(dict.0.cast(), key.cast());
        if prop(kDADiskDescriptionMediaWholeKey) != kCFBooleanTrue.cast()
            || prop(kDADiskDescriptionMediaRemovableKey) != kCFBooleanTrue.cast()
            || prop(kDADiskDescriptionMediaWritableKey) != kCFBooleanTrue.cast()
            || prop(kDADiskDescriptionDeviceInternalKey) != kCFBooleanFalse.cast()
        {
            return Err(reject());
        }
        let string = |key| -> io::Result<String> {
            let value = prop(key);
            let mut buf = [0; 256];
            if value.is_null()
                || CFGetTypeID(value) != CFStringGetTypeID()
                || CFStringGetCString(value.cast(), buf.as_mut_ptr(), 256, kCFStringEncodingUTF8)
                    == 0
            {
                return Err(reject());
            }
            Ok(CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned())
        };
        let number = |key| -> io::Result<u64> {
            let value = prop(key);
            let mut n = 0i64;
            if value.is_null()
                || CFGetTypeID(value) != CFNumberGetTypeID()
                || !CFNumberGetValue(
                    value.cast(),
                    kCFNumberSInt64Type,
                    (&mut n as *mut i64).cast(),
                )
                || n <= 0
            {
                return Err(reject());
            }
            Ok(n as u64)
        };
        // Avoid synthesized APFS / CoreStorage volumes whose mount names
        // need not share their physical disk's BSD number.
        if string(kDADiskDescriptionDeviceProtocolKey)? != "USB"
            || string(kDADiskDescriptionMediaContentKey)? != "FDisk_partition_scheme"
            || number(kDADiskDescriptionMediaBlockSizeKey)? != 512
        {
            return Err(reject());
        }
        let child = format!("{id}s1");
        if !Path::new("/dev").join(&child).try_exists()?
            || fs::read_dir("/dev")?.filter_map(|e| e.ok()).any(|e| {
                let n = e.file_name();
                let n = n.to_string_lossy();
                n.starts_with(&format!("{id}s")) && n != child
            })
        {
            return Err(reject());
        }
        unmounted(id)?;
        let media = DADiskCopyIOMedia(disk.0);
        if media == 0 {
            return Err(reject());
        }
        let mut token = 0;
        let code = IORegistryEntryGetRegistryEntryID(media, &mut token);
        IOObjectRelease(media);
        if code != 0 || token == 0 {
            return Err(reject());
        }
        Ok(Device {
            id: id.into(),
            model: string(kDADiskDescriptionDeviceModelKey)?,
            size: number(kDADiskDescriptionMediaSizeKey)?,
            identity: token.to_string(),
        })
    }
}
pub fn list() -> io::Result<Vec<Device>> {
    Ok(fs::read_dir("/dev")?
        .filter_map(|e| inspect(e.ok()?.file_name().to_str()?).ok())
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
        .custom_flags(libc::O_EXLOCK | libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(format!("/dev/r{}", d.id))?;
    if !disk.metadata()?.file_type().is_char_device() {
        return Err(reject());
    }
    let mut count = 0u64;
    let mut block = 0u32;
    // SAFETY: DKIOCGETBLOCKSIZE and DKIOCGETBLOCKCOUNT have u32/u64 out arguments.
    let fd = disk.as_raw_fd();
    if unsafe { libc::ioctl(fd, 0x40046418, &mut block) } != 0
        || unsafe { libc::ioctl(fd, 0x40086419, &mut count) } != 0
        || block != 512
        || count.checked_mul(512) != Some(d.size)
        || inspect(&d.id)? != *d
    {
        return Err(reject());
    }
    Ok(Locked { disk })
}
pub fn flush(disk: &File) -> io::Result<()> {
    // SAFETY: DKIOCSYNCHRONIZECACHE takes no argument.
    if unsafe { libc::ioctl(disk.as_raw_fd(), 0x20006416) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
