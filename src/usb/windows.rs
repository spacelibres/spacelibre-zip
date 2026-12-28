use super::{Device, reject};
use std::{
    fs::{File, OpenOptions},
    io,
    mem::{offset_of, size_of},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
    ptr::null_mut,
};
use windows_sys::Win32::{
    Storage::FileSystem::*,
    System::{IO::DeviceIoControl, Ioctl::*},
    UI::Shell::{IsUserAnAdmin, ShellExecuteW},
};

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

/// Elevation opens only the picker. No target, confirmation or write command
/// can be passed through the command line.
pub fn elevate(path: &Path) -> io::Result<bool> {
    // SAFETY: no arguments. We never request elevation without a button click.
    if unsafe { IsUserAnAdmin() } != 0 {
        return Ok(false);
    }
    let exe = wide(std::env::current_exe()?.as_os_str());
    let path = std::path::absolute(path)?;
    if !matches!(path.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)|std::path::Prefix::VerbatimDisk(_)))
        || path.as_os_str().encode_wide().any(|c| c == 34 || c == 0)
    {
        return Err(reject());
    }
    let mut args = std::ffi::OsString::from("--usb-picker \"");
    args.push(path);
    args.push("\"");
    let args = wide(&args);
    let verb = wide("runas".as_ref());
    // SAFETY: all strings are NUL-terminated and alive until the call returns.
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            exe.as_ptr(),
            args.as_ptr(),
            std::ptr::null(),
            1,
        )
    };
    if (result as isize) <= 32 {
        return Err(io::Error::last_os_error());
    }
    Ok(true)
}

fn open(name: &str, access: bool, raw: bool) -> io::Result<File> {
    let mut o = OpenOptions::new();
    o.share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
    if access {
        o.read(true).write(true);
    } else {
        o.access_mode(0);
    }
    if raw {
        o.custom_flags(FILE_FLAG_WRITE_THROUGH | FILE_FLAG_NO_BUFFERING);
    }
    o.open(name)
}
fn ctl(file: &File, code: u32, buf: &mut [u8]) -> io::Result<usize> {
    let mut query = [0u8; 12]; // StorageDeviceProperty / PropertyStandardQuery
    let mut n = 0;
    let input = if code == IOCTL_STORAGE_QUERY_PROPERTY {
        query.len() as u32
    } else {
        0
    };
    // SAFETY: synchronous IOCTL on a live handle with bounded input/output;
    // parse only bytes returned by the driver, never cast a bool or union.
    let result = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            code,
            if input == 0 {
                null_mut()
            } else {
                query.as_mut_ptr().cast()
            },
            input,
            if buf.is_empty() {
                null_mut()
            } else {
                buf.as_mut_ptr().cast()
            },
            buf.len() as u32,
            &mut n,
            null_mut(),
        )
    };
    if result == 0 {
        return Err(io::Error::last_os_error());
    }
    if n as usize > buf.len() {
        return Err(reject());
    }
    Ok(n as usize)
}
fn query(file: &File, code: u32, minimum: usize) -> io::Result<Vec<u8>> {
    let mut b = vec![0; 32768];
    let n = ctl(file, code, &mut b)?;
    if n < minimum {
        return Err(reject());
    }
    b.truncate(n);
    Ok(b)
}
fn u32le(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}
fn descriptor_name(b: &[u8], i: usize) -> Option<String> {
    let offset = u32le(b, i) as usize;
    if offset < 36 {
        return None;
    }
    let rest = b.get(offset..)?;
    let end = rest.iter().position(|&b| b == 0)?;
    let text = std::str::from_utf8(&rest[..end]).ok()?.trim();
    (!text.is_empty() && text.is_ascii() && !text.chars().any(char::is_control))
        .then(|| text.to_owned())
}
fn removable(b: &[u8]) -> bool {
    b.len() >= 36 && b[8] == 0 && b[10] == 1 && u32le(b, 28) == BusTypeUsb as u32
}
fn number(volume: &File) -> io::Result<u32> {
    let v = query(volume, IOCTL_STORAGE_GET_DEVICE_NUMBER, 12)?;
    let disk = u32le(&v, 4);
    if u32le(&v, 0) != 7 || disk == 0 || disk == u32::MAX || u32le(&v, 8) != 1 {
        return Err(reject());
    }
    Ok(disk)
}
fn single_volume(layout: &[u8]) -> bool {
    let offset = offset_of!(DRIVE_LAYOUT_INFORMATION_EX, PartitionEntry);
    let width = size_of::<PARTITION_INFORMATION_EX>();
    if layout.len() < offset || u32le(layout, 0) != 0 {
        return false;
    } // MBR only
    let n = u32le(layout, 4) as usize;
    if n == 0 || n > 4 || layout.len() < offset + n * width {
        return false;
    }
    let mut found = false;
    for part in layout[offset..offset + n * width].chunks_exact(width) {
        let kind = part[offset_of!(PARTITION_INFORMATION_EX, Anonymous)];
        if kind == 0 {
            continue;
        }
        if found
            || !matches!(kind, 0x01 | 0x04 | 0x06 | 0x07 | 0x0b | 0x0c | 0x0e)
            || u32le(part, offset_of!(PARTITION_INFORMATION_EX, PartitionNumber)) != 1
            || part[offset_of!(PARTITION_INFORMATION_EX, IsServicePartition)] != 0
        {
            return false;
        }
        found = true;
    }
    found
}
fn inspect(disk: &File, id: &str, index: u32) -> io::Result<Device> {
    let b = query(disk, IOCTL_STORAGE_QUERY_PROPERTY, 36)?;
    if !removable(&b) {
        return Err(reject());
    }
    let model = descriptor_name(&b, 16).ok_or_else(reject)?;
    let serial = descriptor_name(&b, 24).ok_or_else(reject)?;
    let info = query(disk, IOCTL_STORAGE_GET_DEVICE_NUMBER_EX, 40)?;
    if u32le(&info, 12) != 7 || u32le(&info, 16) != index || info[20..36] == [0; 16] {
        return Err(reject());
    }
    let geom = query(disk, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, 32)?;
    let size = u64::from_le_bytes(geom[24..32].try_into().unwrap());
    if u32le(&geom, 20) != 512 || size == 0 {
        return Err(reject());
    }
    let layout = query(disk, IOCTL_DISK_GET_DRIVE_LAYOUT_EX, 8)?;
    if !single_volume(&layout) {
        return Err(reject());
    }
    Ok(Device {
        id: id.into(),
        model: format!("{model} · Disk {index}"),
        size,
        identity: format!(
            "{index}/{serial}/{:x?}/{:x?}",
            &info[20..36],
            &layout[8..12]
        ),
    })
}
fn volume(id: &str, access: bool) -> io::Result<(File, u32)> {
    if !matches!(id.as_bytes(), [b'D'..=b'Z', b':']) {
        return Err(reject());
    }
    let root = wide(format!("{id}\\").as_ref());
    // SAFETY: root is NUL-terminated. DRIVE_REMOVABLE is 2.
    if unsafe { GetDriveTypeW(root.as_ptr()) } != 2 {
        return Err(reject());
    }
    let vol = open(&format!(r"\\.\{id}"), access, false)?;
    let index = number(&vol)?;
    Ok((vol, index))
}
pub fn list() -> io::Result<Vec<Device>> {
    let letters = unsafe { GetLogicalDrives() };
    if letters == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(('D'..='Z')
        .filter(|&letter| letters & (1 << (letter as u32 - 'A' as u32)) != 0)
        .filter_map(|letter| {
            let id = format!("{letter}:");
            let (_vol, n) = volume(&id, false).ok()?;
            let disk = OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .open(format!(r"\\.\PhysicalDrive{n}"))
                .ok()?;
            inspect(&disk, &id, n).ok()
        })
        .collect())
}

pub struct Locked {
    pub disk: File,
    _volume: File,
}
pub fn lock(d: &Device) -> io::Result<Locked> {
    let (vol, n) = volume(&d.id, true)?;
    let disk = open(&format!(r"\\.\PhysicalDrive{n}"), true, true)?;
    if inspect(&disk, &d.id, n)? != *d {
        return Err(reject());
    }
    // Windows refuses this for system, paging and busy volumes. Never force
    // a dismount after lock failure. Closing the volume releases the lock.
    ctl(&vol, FSCTL_LOCK_VOLUME, &mut [])?;
    if number(&vol)? != n || inspect(&disk, &d.id, n)? != *d {
        return Err(reject());
    }
    ctl(&vol, FSCTL_DISMOUNT_VOLUME, &mut [])?;
    Ok(Locked { disk, _volume: vol })
}
pub fn flush(disk: &File) -> io::Result<()> {
    disk.sync_all()
}

#[test]
fn usb_removable_only() {
    let mut b = [0; 36];
    b[28] = 7;
    assert!(!removable(&b));
    b[10] = 1;
    assert!(removable(&b));
    b[28] = 17;
    assert!(!removable(&b));
    assert!(!single_volume(&b));
}
