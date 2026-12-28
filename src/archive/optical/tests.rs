use super::*;
use std::io::Write;
fn fixture() -> Vec<u8> {
    let mut data = vec![0; 64 * 2048];
    let d = &mut data[16 * 2048..];
    d[..7].copy_from_slice(b"\x01CD001\x01");
    d[80..84].copy_from_slice(&64u32.to_le_bytes());
    d[84..88].copy_from_slice(&64u32.to_be_bytes());
    d[128..132].copy_from_slice(&[0, 8, 8, 0]);
    d[2048..2055].copy_from_slice(b"\0CD001\x01");
    let name = b"EL TORITO SPECIFICATION";
    d[2055..2055 + name.len()].copy_from_slice(name);
    d[2048 + 71] = 20;
    d[4096..4103].copy_from_slice(b"\xffCD001\x01");
    let b = &mut data[20 * 2048..];
    b[0] = 1;
    b[28..33].copy_from_slice(&[0xaa, 0x55, 0x55, 0xaa, 0x88]);
    b[40] = 21;
    b[2048] = 1;
    data
}
fn detect(data: &[u8]) -> Option<Image> {
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(data).unwrap();
    let result = probe(&mut file);
    assert_eq!(file.stream_position().unwrap(), data.len() as u64);
    result
}
#[test]
fn cd_boot_alone_is_not_usb_boot() {
    let mut data = fixture();
    assert_eq!(detect(&data), Some(Image::Iso));
    data[..64].fill(0x31);
    data[510..512].copy_from_slice(&[0x55, 0xaa]);
    assert_eq!(detect(&data), Some(Image::Iso));
    data[446] = 0x80;
    data[458..462].copy_from_slice(&256u32.to_le_bytes());
    assert_eq!(detect(&data), Some(Image::Hybrid));
    data[458] = 1;
    assert_eq!(detect(&data), Some(Image::Iso));
    data[458] = 0;
    data[20 * 2048 + 28] = 0;
    assert_eq!(detect(&data), Some(Image::Iso));
    data[16 * 2048 + 84] = 1;
    assert_eq!(detect(&data), None);
    assert_eq!(detect(&data[..4096]), None);
}
#[test]
fn efi_requires_valid_gpt_crc_and_fat() {
    let mut data = fixture();
    data[510..512].copy_from_slice(&[0x55, 0xaa]);
    data[450] = 0xee;
    data[454] = 1;
    data[458] = 255;
    let e = &mut data[1024..1152];
    e[..16].copy_from_slice(&[
        0x28, 0x73, 0x2a, 0xc1, 0x1f, 0xf8, 0xd2, 0x11, 0xba, 0x4b, 0, 0xa0, 0xc9, 0x3e, 0xc9, 0x3b,
    ]);
    e[32] = 100;
    e[40] = 200;
    let crc = crc32fast::hash(e);
    let h = &mut data[512..1024];
    h[..8].copy_from_slice(b"EFI PART");
    h[12] = 92;
    h[24] = 1;
    h[32] = 255;
    h[72] = 2;
    h[80] = 1;
    h[84] = 128;
    h[88..92].copy_from_slice(&crc.to_le_bytes());
    let crc = crc32fast::hash(&h[..92]);
    h[16..20].copy_from_slice(&crc.to_le_bytes());
    assert_eq!(detect(&data), Some(Image::Iso));
    let s = &mut data[100 * 512..];
    s[12] = 2;
    s[13] = 1;
    s[54..57].copy_from_slice(b"FAT");
    s[510..512].copy_from_slice(&[0x55, 0xaa]);
    assert_eq!(detect(&data), Some(Image::Iso));
    let s = &mut data[100 * 512..];
    s[14] = 1;
    s[16] = 1;
    s[17] = 16;
    s[19] = 101;
    s[22] = 1;
    for (i, name) in [b"EFI        ", b"BOOT       ", b"BOOTX64 EFI"]
        .iter()
        .enumerate()
    {
        let e = &mut s[(2 + i) * 512..];
        e[..11].copy_from_slice(*name);
        e[11] = if i == 2 { 0x20 } else { 0x10 };
        e[26] = 2 + i as u8;
        e[29] = 2;
    }
    let pe = &mut s[5 * 512..];
    pe[..2].copy_from_slice(b"MZ");
    pe[60] = 64;
    pe[64..66].copy_from_slice(b"PE");
    pe[64 + 92] = 10;
    assert_eq!(detect(&data), Some(Image::Hybrid));
    data[1024] ^= 1;
    assert_eq!(detect(&data), Some(Image::Iso));
    data[1024] ^= 1;
    data[512 + 16] ^= 1;
    assert_eq!(detect(&data), Some(Image::Iso));
}
