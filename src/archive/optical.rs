//! Read a bounded portion of an optical image. A CD boot catalog by itself
//! does not imply a disk boot path. These are structural hints, not a boot test.
#[cfg(test)]
mod tests;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Image {
    Iso,
    Udf,
    Hybrid,
}

fn word(b: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(b[offset..offset + 4].try_into().unwrap())
}
fn long(b: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(b[offset..offset + 8].try_into().unwrap())
}
fn read<const N: usize>(file: &mut File, at: u64) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    file.seek(SeekFrom::Start(at)).ok()?;
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}
fn boot_catalog(f: &mut File, lba: u32, len: u64) -> bool {
    let Some(b) = read::<64>(f, u64::from(lba) * 2048) else {
        return false;
    };
    b[0] == 1
        && b[30..32] == [0x55, 0xaa]
        && b[..32]
            .as_chunks::<2>()
            .0
            .iter()
            .fold(0u16, |a, x| a.wrapping_add(u16::from_le_bytes(*x)))
            == 0
        && b[32] == 0x88
        && word(&b, 40) > 16
        && u64::from(word(&b, 40)) * 2048 + 512 <= len
        && read::<512>(f, u64::from(word(&b, 40)) * 2048).is_some_and(|s| s.iter().any(|&x| x != 0))
}
fn short(b: &[u8], i: usize) -> u64 {
    u64::from(u16::from_le_bytes([b[i], b[i + 1]]))
}
// Inspect only the start of each directory. Never mount the image or follow
// untrusted FAT chains. A FAT label alone does not make a bootable ESP.
fn efi(f: &mut File, start: u64, end: u64, len: u64) -> bool {
    if start == 0 || start > end || end >= len / 512 {
        return false;
    }
    let Some(s) = read::<512>(f, start * 512) else {
        return false;
    };
    if s[510..] != [0x55, 0xaa]
        || short(&s, 11) != 512
        || !s[13].is_power_of_two()
        || short(&s, 14) == 0
        || !matches!(s[16], 1 | 2)
    {
        return false;
    }
    let sectors = match short(&s, 19) {
        0 => u64::from(word(&s, 32)),
        n => n,
    };
    if sectors == 0 || sectors > end - start + 1 {
        return false;
    }
    let cluster_len = u64::from(s[13]);
    let fat = match short(&s, 22) {
        0 => u64::from(word(&s, 36)),
        n => n,
    };
    let root = start + short(&s, 14) + u64::from(s[16]) * fat;
    let root_len = short(&s, 17).div_ceil(16);
    let base = root + root_len;
    if fat == 0 || base >= start + sectors {
        return false;
    }
    let cluster = |n: u64| {
        n.checked_sub(2)
            .map(|i| base + i * cluster_len)
            .filter(|&at| at + cluster_len <= start + sectors)
    };
    let (mut at, mut count) = if root_len == 0 {
        let Some(at) = cluster(u64::from(word(&s, 44))) else {
            return false;
        };
        (at, cluster_len)
    } else {
        (root, root_len)
    };
    for level in 0..3 {
        let mut next = None;
        'search: for sector in at..at + count.min(8) {
            let Some(block) = read::<512>(f, sector * 512) else {
                return false;
            };
            for e in block.as_chunks::<32>().0 {
                if e[0] == 0 {
                    return false;
                }
                if e[0] == 0xe5 || e[11] & 8 != 0 {
                    continue;
                }
                let directory = e[11] & 16 != 0;
                let Some(first) = cluster(short(e, 26) + (short(e, 20) << 16)) else {
                    continue;
                };
                if level < 2
                    && directory
                    && e[..11].eq_ignore_ascii_case(if level == 0 {
                        b"EFI        "
                    } else {
                        b"BOOT       "
                    })
                {
                    next = Some(first);
                    break 'search;
                }
                if level == 2
                    && !directory
                    && word(e, 28) >= 512
                    && [
                        b"BOOTX64 EFI",
                        b"BOOTAA64EFI",
                        b"BOOTIA32EFI",
                        b"BOOTARM EFI",
                    ]
                    .iter()
                    .any(|n| e[..11].eq_ignore_ascii_case(*n))
                {
                    let Some(pe) = read::<512>(f, first * 512) else {
                        return false;
                    };
                    let offset = word(&pe, 60) as usize;
                    if &pe[..2] == b"MZ"
                        && (64..=418).contains(&offset)
                        && &pe[offset..offset + 4] == b"PE\0\0"
                        && short(&pe, offset + 92) == 10
                    {
                        return true;
                    }
                }
            }
        }
        let Some(n) = next else { return false };
        at = n;
        count = cluster_len;
    }
    false
}
fn gpt(f: &mut File, len: u64) -> Option<bool> {
    let mut h = read::<512>(f, 512)?;
    let n = word(&h, 12) as usize;
    if &h[..8] != b"EFI PART"
        || !(92..=512).contains(&n)
        || long(&h, 24) != 1
        || long(&h, 32) >= len / 512
        || long(&h, 72) != 2
        || word(&h, 84) != 128
    {
        return None;
    }
    let crc = word(&h, 16);
    h[16..20].fill(0);
    if crc32fast::hash(&h[..n]) != crc {
        return None;
    }
    let count = word(&h, 80) as usize;
    if !(1..=256).contains(&count) {
        return None;
    }
    let mut entries = vec![0; count * 128];
    f.seek(SeekFrom::Start(1024)).ok()?;
    f.read_exact(&mut entries).ok()?;
    if crc32fast::hash(&entries) != word(&h, 88) {
        return None;
    }
    const ESP: [u8; 16] = [
        0x28, 0x73, 0x2a, 0xc1, 0x1f, 0xf8, 0xd2, 0x11, 0xba, 0x4b, 0, 0xa0, 0xc9, 0x3e, 0xc9, 0x3b,
    ];
    let mut found = false;
    for entry in entries
        .as_chunks::<128>()
        .0
        .iter()
        .filter(|e| e[..16] != [0; 16])
    {
        let (start, end) = (long(entry, 32), long(entry, 40));
        if start > end || end >= len / 512 {
            return None;
        }
        if entry[..16] == ESP && !found {
            found = efi(f, start, end, len)
        }
    }
    Some(found)
}
fn hybrid(f: &mut File, len: u64, boot: bool) -> bool {
    if !len.is_multiple_of(512) {
        return false;
    }
    let Some(m) = read::<512>(f, 0) else {
        return false;
    };
    if m[510..] != [0x55, 0xaa] {
        return false;
    }
    let mut bios = false;
    let mut esp = false;
    let mut protective = false;
    for p in m[446..510].as_chunks::<16>().0 {
        if *p == [0; 16] {
            continue;
        }
        let start = u64::from(word(p, 8));
        let count = u64::from(word(p, 12));
        if !matches!(p[0], 0 | 0x80) || count == 0 || start + count > len / 512 {
            return false;
        }
        if p[4] == 0xee {
            protective = true
        }
        if p[4] == 0xef {
            esp |= efi(f, start, start + count - 1, len)
        }
        if p[0] == 0x80 && p[4] != 0xee && boot && m[..440].iter().filter(|&&x| x != 0).count() > 32
        {
            bios = true;
        }
    }
    if protective {
        return gpt(f, len) == Some(true);
    }
    bios || esp
}
fn classify(f: &mut File) -> Option<Image> {
    let meta = f.metadata().ok()?;
    let len = meta.len();
    if !meta.is_file() || len < 18 * 2048 {
        return None;
    }
    let mut primary = false;
    let mut boot = false;
    for sector in 16..48 {
        let b = read::<2048>(f, sector * 2048)?;
        if !primary && matches!(&b[1..6], b"NSR02" | b"NSR03") {
            return Some(Image::Udf);
        }
        if !primary && &b[1..6] == b"BEA01" {
            continue;
        }
        if &b[1..7] != b"CD001\x01" {
            return None;
        }
        match b[0] {
            1 => {
                let blocks = word(&b, 80);
                if b[84..88] != blocks.to_be_bytes()
                    || b[128..132] != [0, 8, 8, 0]
                    || blocks < 18
                    || u64::from(blocks) * 2048 > len
                {
                    return None;
                }
                primary = true;
            }
            0 if b[7..].starts_with(b"EL TORITO SPECIFICATION") => {
                boot = boot_catalog(f, word(&b, 71), len)
            }
            255 if primary => {
                return Some(if hybrid(f, len, boot) {
                    Image::Hybrid
                } else {
                    Image::Iso
                });
            }
            255 => return None,
            _ => {}
        }
    }
    None
}
/// Restores the stream cursor for the normal archive reader.
pub fn probe(f: &mut File) -> Option<Image> {
    let pos = f.stream_position().ok()?;
    let result = classify(f);
    f.seek(SeekFrom::Start(pos)).ok()?;
    result
}
pub fn identify(path: &Path) -> Option<Image> {
    if !path.is_file() {
        return None;
    }
    probe(&mut File::open(path).ok()?)
}
