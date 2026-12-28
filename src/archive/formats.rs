//! One registry drives detection, file dialogs, save names and the round-trip matrix.
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Zip,
    ModelZip,
    Glb,
    Seven,
    Rar,
    Tar,
    Cpio,
    Ar,
    Cab,
    Lha,
    Arj,
    Arc,
    Zoo,
    Sq,
    T64,
    D64,
    Lynx,
    Adf,
    Dms,
    Hdf,
    Atr,
    Lzx,
    Ha,
    Wim,
    Swm,
    Esd,
    Squash,
    Cram,
    Iso,
    Udf,
    Uue,
    Xxe,
    MacBinary,
    AppleSingle,
    AppleDouble,
    BinHex,
    Stream,
    Ace,
    DosJar,
    Uc2,
    Sqz,
    Hyp,
    Ice,
    PackIce,
    Fat,
    Msa,
    Imd,
    D88,
    Td0,
    Cqm,
    Edsk,
    Rpm,
    SourceRpm,
    Xar,
    Pna,
    Sit,
    Cpt,
    Zpaq,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub kind: Kind,
    pub suffix: &'static str,
    pub label: &'static str,
    pub codec: Option<&'static str>,
}
impl Format {
    /// Geometry of the FAT12 writer. All targets use 80 cylinders, two
    /// sides and 512-byte sectors.
    pub fn floppy_sectors_per_track(self) -> Option<u16> {
        match self.kind {
            Kind::Msa | Kind::D88 | Kind::Td0 | Kind::Cqm | Kind::Edsk => Some(9),
            Kind::Fat | Kind::Imd => Some(18),
            _ => None,
        }
    }
    /// Standard and extended CPCEMU disk layouts share a registry entry.
    pub fn standard_dsk(mut self, standard: bool) -> Self {
        if self.kind == Kind::Edsk {
            self.suffix = if standard { "dsk" } else { "edsk" };
        }
        self
    }
    pub fn writable(self) -> bool {
        !matches!(
            self.kind,
            Kind::SourceRpm | Kind::DosJar | Kind::Glb | Kind::ModelZip
        )
    }
    pub fn single(self) -> bool {
        matches!(
            self.kind,
            Kind::Stream
                | Kind::Uue
                | Kind::Xxe
                | Kind::AppleDouble
                | Kind::Sq
                | Kind::Ice
                | Kind::PackIce
        )
    }
    pub fn flat(self) -> bool {
        matches!(
            self.kind,
            Kind::Ar
                | Kind::Arc
                | Kind::Zoo
                | Kind::T64
                | Kind::D64
                | Kind::Lynx
                | Kind::AppleSingle
                | Kind::MacBinary
                | Kind::BinHex
                | Kind::Atr
                | Kind::Uc2
                | Kind::Sqz
                | Kind::Hyp
        )
    }
    pub fn password(self) -> bool {
        matches!(self.kind, Kind::Zip | Kind::Seven | Kind::Rar)
    }
    pub fn levels(self) -> bool {
        self.codec == Some("gzip")
            || matches!(
                self.kind,
                Kind::Zip
                    | Kind::Seven
                    | Kind::Rar
                    | Kind::Td0
                    | Kind::Dms
                    | Kind::Ace
                    | Kind::Rpm
                    | Kind::Arc
                    | Kind::Zoo
                    | Kind::Lzx
                    | Kind::Ha
            )
    }
    pub fn matches(self, path: &Path) -> bool {
        path.file_name().and_then(|s| s.to_str()).is_some_and(|s| {
            s.len()
                .checked_sub(self.suffix.len() + 1)
                .and_then(|i| s.get(i..))
                .and_then(|tail| tail.strip_prefix('.'))
                .is_some_and(|ext| ext.eq_ignore_ascii_case(self.suffix))
        })
    }
}

macro_rules! formats {
    ( $( $kind:ident $ext:literal $label:literal, )+ ; $( $codec:literal $s:literal $name:literal, )+ ) => {
        pub const FORMATS: &[Format] = &[
            $( Format{kind:Kind::$kind,suffix:$ext,label:$label,codec:None}, )+
            $( Format{kind:Kind::Tar,suffix:concat!("tar.",$s),label:concat!("TAR + ",$name),codec:Some($codec)}, )+
            $( Format{kind:Kind::Cpio,suffix:concat!("cpio.",$s),label:concat!("CPIO + ",$name),codec:Some($codec)}, )+
            $( Format{kind:Kind::Stream,suffix:$s,label:$name,codec:Some($codec)}, )+
        ];
    }
}
formats! {
    Zip "zip" "ZIP",
    Glb "glb" "GLB 2.0",
    ModelZip "3mf" "3MF",
    ModelZip "kmz" "KMZ",
    ModelZip "usdz" "USDZ",
    ModelZip "zae" "COLLADA ZAE",
    ModelZip "ifczip" "IFCZIP",
    ModelZip "fcstd" "FreeCAD FCStd",
    ModelZip "3dxml" "3DXML",
    ModelZip "3tz" "3D Tiles 3TZ",
    ModelZip "slpk" "I3S SLPK",
    Seven "7z" "7Z",
    Rar "rar" "RAR 5",
    Tar "tar" "TAR",
    Cpio "cpio" "CPIO",
    Ar "ar" "AR",
    Cab "cab" "CAB",
    Lha "lzh" "LZH",
    Arj "arj" "ARJ",
    Xar "xar" "XAR",
    Pna "pna" "PNA",
    Sit "sit" "StuffIt",
    Cpt "cpt" "Compact Pro",
    Zpaq "zpaq" "ZPAQ",
    Wim "wim" "WIM",
    Swm "swm" "SWM",
    Esd "esd" "ESD · LZMS",
    Squash "squashfs" "SquashFS",
    Cram "cramfs" "CramFS",
    Iso "iso" "ISO 9660",
    Udf "udf" "UDF",
    Uue "uue" "UUEncode",
    Xxe "xxe" "XXEncode",
    MacBinary "macbin" "MacBinary",
    AppleSingle "applesingle" "AppleSingle",
    AppleDouble "appledouble" "AppleDouble",
    BinHex "hqx" "BinHex 4.0",
    Rpm "rpm" "RPM",
    Arc "arc" "ARC",
    Zoo "zoo" "ZOO",
    Ace "ace" "ACE",
    Lzx "lzx" "Amiga LZX",
    Ha "ha" "HA",
    DosJar "j" "DOS JAR",
    Uc2 "uc2" "UC2",
    Sq "sq" "SQ",
    Sqz "sqz" "SQZ",
    Hyp "hyp" "HYP",
    Ice "ice" "DOS ICE",
    PackIce "pi9" "Pack-Ice",
    D64 "d64" "D64",
    T64 "t64" "T64",
    Lynx "lnx" "Lynx",
    Adf "adf" "ADF",
    Hdf "hdf" "HDF",
    Dms "dms" "DMS",
    Fat "img" "FAT12",
    Msa "msa" "Atari MSA",
    Imd "imd" "ImageDisk IMD",
    D88 "d88" "D88",
    Td0 "td0" "TeleDisk TD0",
    Cqm "cqm" "CopyQM CQM",
    Edsk "edsk" "CPCEMU DSK / EDSK",
    Atr "atr" "ATR",
    ;
    "gzip" "gz" "Gzip",
    "bzip2" "bz2" "Bzip2",
    "xz" "xz" "XZ",
    "zstd" "zst" "Zstandard",
    "lz4" "lz4" "LZ4",
    "lzma" "lzma" "LZMA",
    "lzip" "lz" "Lzip",
    "brotli" "br" "Brotli",
    "snappy" "sz" "Snappy",
    "compress" "Z" "Compress",
    "zlib" "zlib" "Zlib",
    "deflate" "deflate" "Deflate",
    "lzop" "lzo" "LZOP",
    "lzf" "lzf" "LZF",
    "lzfse" "lzfse" "LZFSE",
    "bzip3" "bz3" "Bzip3",
}

// Related file types open as their underlying container. They are not signing,
// installation or document authoring formats and never inflate the format count.
const ALIASES: &[(&str, &[&str])] = &[
    ("applesingle", &["as"]),
    ("tar.lzo", &["tzo"]),
    ("tar.bz3", &["tbz3"]),
    ("lzo", &["lzop"]),
    ("bz3", &["bzip3"]),
    ("glb", &["vrm"]),
    ("tar.gz", &["tgz", "crate", "unitypackage"]),
    ("tar.Z", &["taz"]),
    ("uc2", &["ue2"]),
    ("sq", &["sq2", "qqq"]),
    ("img", &["ima", "st"]),
    ("edsk", &["dsk"]),
    ("squashfs", &["sqfs", "sfs"]),
    ("cramfs", &["cram"]),
    ("xar", &["pkg", "mpkg"]),
    ("rpm", &["srpm"]),
    ("arc", &["pak"]),
    ("tar.bz2", &["tbz2", "tbz", "tb2"]),
    ("tar.xz", &["txz"]),
    ("tar.zst", &["tzst"]),
    ("tar.lz", &["tlz"]),
    ("tar.lzma", &["tlzma"]),
    ("tar.lz4", &["tlz4"]),
    ("gz", &["gzip"]),
    ("bz2", &["bzip2", "bz"]),
    ("zst", &["zstd"]),
    ("sz", &["snappy"]),
    ("br", &["brotli"]),
    ("lz", &["lzip"]),
    ("lzh", &["lha"]),
    ("uue", &["uu"]),
    ("ar", &["a", "deb", "udeb", "ipk"]),
    ("cab", &["themepack", "deskthemepack"]),
    (
        "zip",
        &[
            "jar",
            "war",
            "ear",
            "aar",
            "apk",
            "aab",
            "apks",
            "xapk",
            "ipa",
            "xpi",
            "epub",
            "cbz",
            "docx",
            "xlsx",
            "pptx",
            "docm",
            "xlsm",
            "pptm",
            "odt",
            "ods",
            "odp",
            "odg",
            "vsix",
            "nupkg",
            "whl",
            "appx",
            "msix",
            "msixbundle",
            "appxbundle",
            "ora",
            "kra",
            "npz",
            "love",
            "pk3",
            "pk4",
            "zipx",
            "zxp",
            "sxc",
            "pages",
            "numbers",
            "xps",
            "oxps",
            "jmod",
        ],
    ),
    ("7z", &["cb7"]),
    ("rar", &["cbr"]),
    ("tar", &["cbt"]),
];
pub fn extensions() -> Vec<&'static str> {
    FORMATS
        .iter()
        .map(|f| f.suffix)
        .chain(["001", "002", "r00", "z01"])
        .chain(ALIASES.iter().flat_map(|(_, list)| list.iter().copied()))
        .collect()
}
pub fn format(path: &Path) -> Option<Format> {
    if path.file_name().and_then(|s| s.to_str()).is_some_and(|s| {
        let lower = s.to_ascii_lowercase();
        [".srpm", ".src.rpm", ".nosrc.rpm"]
            .iter()
            .any(|suffix| lower.ends_with(suffix))
    }) {
        return Some(Format {
            kind: Kind::SourceRpm,
            suffix: "srpm",
            label: "SRPM",
            codec: None,
        });
    }
    if path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|s| s.to_ascii_lowercase().ends_with(".sit.bin"))
    {
        return FORMATS.iter().find(|f| f.kind == Kind::Sit).copied();
    }
    if let Some(f) = FORMATS.iter().find(|f| f.matches(path)) {
        return Some(*f);
    }
    let ext = path.extension()?.to_str()?;
    if ext.len() == 3
        && ext.as_bytes()[0].eq_ignore_ascii_case(&b'r')
        && ext.as_bytes()[1..].iter().all(u8::is_ascii_digit)
    {
        return FORMATS.iter().find(|f| f.kind == Kind::Rar).copied();
    }
    let (target, _) = ALIASES
        .iter()
        .find(|(_, list)| list.iter().any(|s| ext.eq_ignore_ascii_case(s)))?;
    FORMATS
        .iter()
        .find(|f| f.suffix == *target)
        .copied()
        .map(|f| f.standard_dsk(ext.eq_ignore_ascii_case("dsk")))
}
pub fn supported(path: &Path) -> bool {
    format(path).is_some() || super::volumes::logical_name(path).is_some()
}
pub fn stem(path: &Path) -> String {
    if let Some(base) = super::volumes::numeric(path) {
        return stem(&base);
    }
    if let Some(base) = super::volumes::logical_name(path) {
        return base
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
    }
    if let Some(f) = format(path)
        && f.matches(path)
        && let Some(s) = path.file_name().and_then(|s| s.to_str())
    {
        return s[..s.len() - f.suffix.len() - 1].to_owned();
    }
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// Probe common signatures when an explicit Open has an unfamiliar suffix.
/// Only read the initial header. Do not try to execute self-extracting archives.
pub(super) fn detect(path: &Path, file: &mut std::fs::File) -> super::Result<Format> {
    use std::io::{Read, Seek};
    if path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|s| s.starts_with("._"))
    {
        let mut id = [0; 4];
        let n = file.read(&mut id)?;
        file.rewind()?;
        if n == 4 && matches!(id, [0, 5, 22, 7] | [7, 22, 5, 0]) {
            return format(Path::new("entry.appledouble")).ok_or(super::Error::Unsupported);
        }
    }
    let known = format(path);
    if known.is_none_or(|f| matches!(f.kind, Kind::Iso | Kind::Fat))
        && let Some(image) = super::optical::probe(file)
    {
        let kind = if image == super::optical::Image::Udf {
            Kind::Udf
        } else {
            Kind::Iso
        };
        return FORMATS
            .iter()
            .find(|f| f.kind == kind)
            .copied()
            .ok_or(super::Error::Unsupported);
    }
    if let Some(fmt) = known {
        if fmt.kind == Kind::Ice {
            let mut id = [0; 4];
            file.read_exact(&mut id)?;
            file.rewind()?;
            if super::pack_ice::header(&id) {
                return FORMATS
                    .iter()
                    .find(|f| f.kind == Kind::PackIce)
                    .copied()
                    .ok_or(super::Error::Unsupported);
            }
        }
        return Ok(fmt);
    }
    let mut buf = [0u8; 512];
    let n = file.read(&mut buf)?;
    file.rewind()?;
    let header = &buf[..n];
    if header.get(7..14) == Some(b"**ACE**") {
        return format(Path::new("input.ace")).ok_or(super::Error::Unsupported);
    }
    let sigs: &[(&[u8], &str)] = &[
        (b"PK\x03\x04", "zip"),
        (b"glTF", "glb"),
        (b"DMS!", "dms"),
        (&[0, 5, 22, 0], "applesingle"),
        (&[0, 22, 5, 0], "applesingle"),
        (&[0, 5, 22, 7], "appledouble"),
        (&[7, 22, 5, 0], "appledouble"),
        (b"PK\x05\x06", "zip"),
        (b"7z\xbc\xaf\x27\x1c", "7z"),
        (b"Rar!\x1a\x07", "rar"),
        (&lzo1x::lzop::MAGIC, "lzo"),
        (b"BZ3v1", "bz3"),
        (b"ZV\x00", "lzf"),
        (b"ZV\x01", "lzf"),
        (b"bvx2", "lzfse"),
        (b"bvx1", "lzfse"),
        (b"bvxn", "lzfse"),
        (b"bvx-", "lzfse"),
        (b"MSWIM\0\0\0", "wim"),
        (b"hsqs", "squashfs"),
        (b"\x45\x3d\xcd\x28", "cramfs"),
        (b"\x28\xcd\x3d\x45", "cramfs"),
        (b"xar!", "xar"),
        (super::pna::SIGNATURE, "pna"),
        (b"SIT!", "sit"),
        (b"(This file must be converted with BinHex 4.0)", "hqx"),
        (b"StuffIt (c)", "sit"),
        (super::zpaq::TAG, "zpaq"),
        (b"EXTENDED CPC DSK File\r\nDisk-Info\r\n", "edsk"),
        (b"MV - CPCEMU Disk-File\r\nDisk-Info\r\n", "edsk"),
        (b"MSCF", "cab"),
        (b"LZX", "lzx"),
        (b"UC2\x1a", "uc2"),
        (b"HLSQZ1", "sqz"),
        (b"\x1aHP", "hyp"),
        (b"\x1aST", "hyp"),
        (b"C64S tape image file", "t64"),
        (b"C64 tape image file", "t64"),
        (b"\x96\x02", "atr"),
        (b"\x76\xff", "sq"),
        (b"\xfa\xff", "sq"),
        (b"070701", "cpio"),
        (b"070702", "cpio"),
        (b"\xed\xab\xee\xdb", "rpm"),
        (b"!<arch>\n", "ar"),
        (b"\x1f\x8b", "gz"),
        (b"\xfd7zXZ\0", "xz"),
        (b"BZh", "bz2"),
        (b"\x28\xb5\x2f\xfd", "zst"),
        (b"\x04\x22\x4d\x18", "lz4"),
        (b"LZIP", "lz"),
        (b"\x1f\x9d", "Z"),
    ];
    let suffix = if super::pack_ice::header(header) {
        "pi9"
    } else if header.first() == Some(&0) && header.get(102..106) == Some(b"mBIN") {
        "macbin"
    } else if header.get(14..18) == Some(b"\x1aJar")
        && unarc_rs::jar::jar_archive::JarHeader::load_from(header).is_ok()
    {
        "j"
    } else if header.get(257..262) == Some(b"ustar") {
        "tar"
    } else {
        sigs.iter()
            .find(|(magic, _)| header.starts_with(magic))
            .map(|(_, s)| *s)
            .ok_or(super::Error::Unsupported)?
    };
    FORMATS
        .iter()
        .find(|f| f.suffix == suffix)
        .copied()
        .ok_or(super::Error::Unsupported)
}
