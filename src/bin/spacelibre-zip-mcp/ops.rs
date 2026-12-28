use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;
use serde_json::{Value, json};
use spacelibre_zip::archive::{self as ar, Error, FORMATS, Kind, Progress};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone)]
pub struct Workspace {
    pub root: PathBuf,
    pub write: bool,
}

#[derive(Debug)]
pub struct Failure(pub Value);
pub type Result<T = Value> = std::result::Result<T, Failure>;
#[test]
fn output_failure_includes_stage_without_private_paths() {
    let e = Error::Output(
        ar::OutputStage::Publish,
        std::io::Error::from_raw_os_error(5),
    );
    assert_eq!(
        Failure::from(e).0,
        json!({"error":"extraction_output_error","stage":"publish","os_code":5})
    );
}
fn fail(code: &str) -> Failure {
    Failure(json!({"error":code}))
}
impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        // Never send OS paths or arbitrary decoder diagnostics to a client.
        fail(match e {
            Error::Unsafe(_) => "unsafe_path_or_entry",
            Error::Duplicate(_) => "duplicate_entry",
            Error::Limit => "engine_limit",
            Error::Password => "password_required",
            Error::Cancelled => "cancelled",
            Error::Changed => "changed_or_corrupt",
            Error::Volume(n) => {
                return Failure(json!({"error":"invalid_or_missing_volume","volume":n}));
            }
            Error::Exists => "output_exists",
            Error::Unsupported => "unsupported",
            Error::SingleFile => "single_file_required",
            Error::FlatOnly => "flat_files_only",
            Error::ArcName(_) => "arc_ascii_8_3",
            Error::ZooName(_) => "zoo_ascii_8_3",
            Error::Uc2Name(_) => "uc2_uppercase_8_3",
            Error::SqzName(_) => "sqz_ascii_8_3",
            Error::HypName(_) => "hyp_ascii_8_3",
            Error::PackIceRun => "pack_ice_empty_or_literal_run",
            Error::SqName(_) => "sq_ascii_8_3",
            Error::PrgName(_) => "t64_prg_name",
            Error::D64Name(_) => "d64_cbm_name",
            Error::LynxName(_) => "lynx_cbm_name",
            Error::AmigaName(_) => "amiga_name",
            Error::AppleFork => "apple_fork_pair",
            Error::MacFork => "mac_fork_pair",
            Error::CptFork => "cpt_fork_pair",
            Error::AceName(_) => "ace_name",
            Error::AtrName(_) => "atr_dos_name",
            Error::HaName(_) => "ha_ascii_name",
            Error::PrgAddress(_) => "t64_prg_address",
            Error::LatinOnly(_) => "latin1_only",
            Error::MacName(_) => "mac_roman_31_bytes",
            Error::Output(stage, e) => {
                use ar::OutputStage;
                let stage = match stage {
                    OutputStage::Prepare => "prepare",
                    OutputStage::Directory => "directory",
                    OutputStage::Create => "create",
                    OutputStage::Write => "write",
                    OutputStage::Publish => "publish",
                };
                return Failure(
                    json!({"error":"extraction_output_error","stage":stage,"os_code":e.raw_os_error()}),
                );
            }
            Error::Other(_) => "archive_or_io_error",
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Formats {
    /// Optional canonical suffix such as zip, tar.zst or bz3.
    suffix: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Inspect {
    /// One-based ZPAQ journal version. Defaults to latest.
    snapshot: Option<usize>,
    /// Zero-based start of the ZPAQ history page (up to 100 versions).
    history_offset: Option<usize>,
    /// Relative path of the archive or a volume.
    archive: String,
    /// Zero-based entry index.
    offset: Option<usize>,
    /// Entries per page, 1 to 100. Defaults to 50.
    limit: Option<usize>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Test {
    /// One-based ZPAQ journal version. Defaults to latest.
    snapshot: Option<usize>,
    /// Relative path of the archive or a volume.
    archive: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Extract {
    /// One-based ZPAQ journal version. Use the same value as archive_inspect.
    snapshot: Option<usize>,
    archive: String,
    /// Existing relative parent folder. Omit for the workspace root.
    parent: Option<String>,
    /// Set true only for full extraction. Otherwise supply entries.
    #[serde(default)]
    all: bool,
    /// Exact case-sensitive file or directory names from archive_inspect.
    #[serde(default)]
    entries: Vec<String>,
}
#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Split {
    Auto,
    Pna,
    Z01,
    Zip64,
}

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum AtrLayout {
    Auto,
    Dos20s,
    Dos25,
    Dos20d,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Create {
    /// ATR only. Auto selects the smallest DOS 2 image that fits.
    atr_layout: Option<AtrLayout>,
    /// HA only. Force HSC on nonempty files up to 16 MiB. Omit level.
    #[serde(default)]
    ha_hsc: bool,
    /// Compact Pro only. Pair selected .rsrc files with matching files in the same directory.
    /// Both must be nonempty. By default .rsrc files are ordinary members.
    #[serde(default)]
    cpt_resource_forks: bool,
    /// One or more files or directories under the workspace.
    inputs: Vec<String>,
    /// Relative logical output name with a canonical suffix, e.g. photos.zip.
    output: String,
    /// ZIP, 7Z, RAR, ARC, ZOO, Amiga LZX, HA, ACE, DMS, RPM or TD0. 0 store, 1 fast, 6 normal, 9 best (TeleDisk 2.x LZHUF for TD0).
    level: Option<i64>,
    /// Omit for one archive. Minimum 4096 bytes, 65536 for z01 and zip64.
    part_bytes: Option<u64>,
    /// With part_bytes, auto uses numbered parts except native RAR and SWM. Use pna for native .part1.pna, z01 or zip64 for ZIP only.
    split: Option<Split>,
    /// PNA only. Group entries in one Deflate stream. Default false.
    #[serde(default)]
    solid: bool,
    /// ZPAQ only. Write a complete journal snapshot, no splitting.
    #[serde(default)]
    journal: bool,
    /// Read a previous ZPAQ journal. Only supplied inputs are in the new snapshot. The original is unchanged.
    previous: Option<String>,
}

impl Workspace {
    pub fn formats(&self, q: Formats) -> Value {
        let mut rows = Vec::new();
        for f in FORMATS {
            if q.suffix.as_ref().is_some_and(|s| {
                let ext = s.trim_start_matches('.');
                !(f.suffix.eq_ignore_ascii_case(ext)
                    || (f.kind == Kind::Edsk && ext.eq_ignore_ascii_case("dsk")))
            }) {
                continue;
            }
            let modes: &[&str] = match f.kind {
                _ if !f.writable() => &[],
                Kind::Zip => &["auto", "z01", "zip64"],
                Kind::Pna => &["auto", "pna"],
                _ => &["auto"],
            };
            let mut row = json!({
                "name":f.label, "suffix":f.suffix, "create":f.writable(),
                "single_file":f.single(), "levels":f.levels(), "split":modes
            });
            if f.codec == Some("gzip") {
                row["profile"] = json!({"levels":{"0-8":"Gzip / DEFLATE","9":"Zopfli / DEFLATE (slow)"},"default_level":6});
            }
            if f.kind == Kind::Glb {
                row["profile"] = json!({"container":"GLB 2.0", "external_resources":false,
                  "extract":["JSON","BIN","embedded images","Draco streams","static triangle OBJ when decodable"],
                  "max_input_bytes":134217728,"max_triangles":500000,"aliases":["vrm"]});
            }
            if f.kind == Kind::ModelZip {
                row["profile"] =
                    json!({"container":"ZIP","extract":"members only","semantic_validation":false});
            }
            if f.kind == Kind::Rpm {
                row["profile"] = json!({"write_version":"4","write":["cpio","cpio.gz"],
                    "arch":"noarch","signed":false,"scripts":false,"install_root":"/opt/spacelibre-data-<id>/",
                    "data_license":"NOASSERTION","package_version":"1-1","max_write_entries":8192,
                    "max_input_bytes":67108864,"max_write_path_bytes":1024,
                    "read_only_suffixes":["srpm","src.rpm","nosrc.rpm"]});
            }
            if f.kind == Kind::DosJar {
                row["profile"] = json!({"read":"JAR32 1.02","verified_presets":[1,2,3,4],"write":[],
                    "solid":true,"max_input_bytes":256<<20,"max_output_bytes":256<<20,
                    "max_directory_bytes":16<<20,"per_file_packed_size":false,
                    "checksum":["header","file records","directory records"],"encrypted":false});
            }
            if f.kind == Kind::Uc2 {
                row["profile"] = json!({"write":[3],"write_names":"uppercase ASCII 8.3","flat_write":true,
                    "max_write_entries":65535,"max_write_file_bytes":64<<20,
                    "max_archive_bytes":256<<20,"max_read_file_bytes":256<<20,
                    "checksum":"UC2 XOR-16","encrypted":false,"damage_protection":false,
                    "native_volumes":false,"revisions":false});
            }
            if f.kind == Kind::Sqz {
                row["profile"] = json!({"read":[0,1,2,3,4],"write":[0,1],
                    "write_names":"ASCII 8.3","flat_write":true,"max_archive_bytes":256<<20,
                    "max_read_file_bytes":256<<20,"max_compress_bytes":16<<20,
                    "checksum":["header sum","CRC-32"],"encrypted":false});
            }
            if f.kind == Kind::Hyp {
                row["profile"] = json!({"read":["ST","HP"],"write":["ST","HP"],
                    "verified_version":"0x25","write_names":"ASCII 8.3","flat_write":true,
                    "max_archive_bytes":256<<20,"max_read_file_bytes":256<<20,
                    "max_compress_bytes":16<<20,"checksum":"add-rotate-32 on packed bytes",
                    "encrypted":false,"native_volumes":false});
            }
            if f.kind == Kind::Ice {
                row["profile"] = json!({"read":["LH1"],"write":["LH1"],"window_bytes":4096,
                    "max_file_bytes":256<<20,"stored_filename":false,"checksum":false,
                    "encrypted":false,"native_volumes":false,"signature":false});
            }
            if f.kind == Kind::PackIce {
                row["profile"] = json!({"write":["ICE!"],"verified_read":["ICE!"],
                    "max_write_file_bytes":32<<20,"max_read_file_bytes":256<<20,
                    "max_literal_run":33037,"empty_file":false,"picture_write":false,
                    "stored_filename":false,"checksum":false,"encrypted":false,"native_volumes":false});
            }
            if f.kind == Kind::Ha {
                row["profile"] = json!({"read":[0,1,2,14],"write":[0,1,2,14],"write_names":"ASCII",
                    "ha_hsc":true,"max_hsc_write_bytes":16<<20,"max_auto_hsc_bytes":4<<20,
                    "max_path_bytes":255,"max_entry_bytes":256<<20,"max_asc_write_bytes":16<<20,
                    "max_write_entries":65535,"checksum":"CRC-32","encrypted":false,
                    "levels":{"0":[0],"1":[0,1],"6":[0,1],"9":[0,1,2]},"default_level":6});
            }
            if f.kind == Kind::Lzx {
                row["profile"] = json!({"read":[0,2],"write":[0,2],"read_merged":true,"write_merged":false,
                    "write_names":"Latin-1 paths with / separators, directory paths include trailing /",
                    "implicit_parents":true,"empty_directory_marker":"/","max_path_bytes":255,
                    "max_entry_bytes":256<<20,"max_read_group_bytes":256<<20,
                    "max_packed_group_bytes":256<<20,"checksum":"CRC-32","encrypted":false,
                    "levels":{"0":[0],"1":[0,2],"6":[0,2],"9":[0,2]},"default_level":6});
            }
            if f.kind == Kind::Atr {
                row["profile"] = json!({"flat_files_only":true,"max_write_files":64,
                    "write_names":"uppercase ASCII 8.3 letters, digits or underscore",
                    "write_layouts":["dos20s","dos25","dos20d"],"default_layout":"auto",
                    "min_blocks_per_file":1,"layouts":{
                        "dos20s":{"blocks":707,"data_bytes_per_block":125,"image_bytes":92176},
                        "dos25":{"blocks":1010,"data_bytes_per_block":125,"image_bytes":133136},
                        "dos20d":{"blocks":707,"data_bytes_per_block":253,"image_bytes":183952}},
                    "compressed":false,"encrypted":false,"checksum":false,"bootable":false});
            }
            if f.kind == Kind::Ace {
                row["profile"] = json!({"write_version":"1.0","write":["store","lz77"],"solid_write":false,
                    "write_names":"ASCII","max_write_path_bytes":255,"dictionary_bytes":4096,
                    "max_compress_bytes":16777216,"max_archive_bytes":268435456,"write_encrypted":false,
                    "crc32":true,"store_if_larger":true});
            }
            if f.kind == Kind::Dms {
                row["profile"] = json!({"write_filesystem":"OFS","write_names":"1-30 Latin-1 bytes per component",
                    "write_image_bytes":[901120,1802240],"write_tracks":80,"data_bytes_per_block":488,
                    "write":["NOCOMP","SIMPLE","QUICK","MEDIUM","DEEP"],"read_only_methods":["HEAVY1","HEAVY2"],
                    "max_method_by_level":[0,1,1,1,2,2,3,3,4,4],"smallest_per_track":true,
                    "bootable":false,"write_encrypted":false,"track_crc16":true});
            }
            if matches!(f.kind, Kind::Adf | Kind::Hdf) {
                let ofs = f.kind == Kind::Adf;
                row["profile"] = json!({"write_filesystem":if ofs {"OFS"} else {"FFS"},
                    "write_names":"1-30 Latin-1 bytes per component",
                    "write_image_bytes":if ofs {901120} else {4194304},
                    "block_size":512,"data_bytes_per_block":if ofs {488} else {512},
                    "write_partitioned":false,"bootable":false,"compressed":false,
                    "encrypted":false,"metadata_checksum":true,"data_checksum":ofs});
            }
            if f.kind == Kind::Lynx {
                row["profile"] = json!({"flat_files_only":true,"write":["prg","seq","usr"],
                    "write_names":"unique 1-16 uppercase ASCII letters, digits, internal spaces or hyphens + lowercase extension",
                    "read_only_types":["rel","del"],"max_write_files":4096,
                    "max_write_blocks_per_file":65535,"data_bytes_per_block":254,
                    "compressed":false,"encrypted":false,"checksum":false});
            }
            if f.kind == Kind::D64 {
                row["profile"] = json!({"flat_files_only":true,"write":["prg","seq","usr"],
                    "write_names":"unique 1-16 uppercase ASCII letters, digits, internal spaces or hyphens + lowercase extension",
                    "write_tracks":35,"write_image_bytes":174848,"max_write_files":144,
                    "write_data_blocks":664,"data_bytes_per_block":254,"min_blocks_per_file":1,
                    "compressed":false,"encrypted":false,"checksum":false});
            }
            if f.kind == Kind::T64 {
                row["profile"] = json!({"version":"1.1","flat_files_only":true,"write":["prg"],
                    "entry_type":1,"compressed":false,"encrypted":false,"max_write_files":63,
                    "write_names":"1-16 uppercase ASCII letters, digits, internal spaces or hyphens + .prg",
                    "load_address":"first two bytes, little endian","max_write_end_exclusive":65535,
                    "min_write_bytes":3,"checksum":false});
            }
            if f.kind == Kind::Sq {
                row["profile"] = json!({"read":["sq","sq2"],"write":["sq"],
                    "write_names":"ASCII 8.3","max_entry_bytes":256<<20,
                    "compression":"RLE90 + Huffman","checksum":"sum16","encrypted":false});
            }
            if f.kind == Kind::Zoo {
                row["profile"] = json!({"flat_files_only":true,"write_names":"ASCII 8.3",
                    "max_entry_bytes":256 << 20,"max_write_archive_bytes":u32::MAX,"encrypted":false,
                    "write":[0,1,2],"default_level":6,
                    "levels":{"0":[0],"1":[0,1],"6":[0,1,2],"9":[0,1,2]},
                    "lh5_max_bytes":{"6":4<<20,"9":16<<20}});
            }
            if f.kind == Kind::Arc {
                row["profile"] = json!({"flat_files_only":true,"write_names":"ASCII 8.3",
                    "max_entry_bytes":256 << 20,"encrypted":false,
                    "write":[2,3,4,8,9],"default_level":6,
                    "levels":{"0":[2],"1":[2,3],"6":[2,3,4],"9":[2,3,4,8,9]}});
            }
            if f.kind == Kind::Pna {
                row["profile"] = json!({
                    "version":"0.0", "read":["store","deflate","zstd","xz"],
                    "write":["deflate"], "solid":true, "native_split":true, "encrypted":false
                });
            }
            if f.kind == Kind::Zpaq {
                row["profile"] = json!({"streaming":true,"journaling":true,"encrypted":false,
                    "restore":"by_version","default_snapshot":"latest","previous":true,"journal_split":false,
                    "methods":["store","single CM order 0 or 1","zpaq 7.15 LZ77 rb=0"],"postprocessor":"recognized LZ77 only","max_block_bytes":67108864});
            }
            if f.kind == Kind::BinHex {
                row["profile"] = json!({"version":"4.0","max_write_name_bytes":31,"name_encoding":"Mac Roman",
                    "max_combined_fork_bytes":67108864,"resource_fork_suffix":".rsrc","crc16":["header","data","resource"]});
            }
            if matches!(f.kind, Kind::AppleSingle | Kind::AppleDouble) {
                row["profile"] = json!({"write_version":2,"resource_only":f.kind==Kind::AppleDouble,
                    "optional_explicit_pair":f.kind==Kind::AppleSingle,"resource_fork_suffix":".rsrc",
                    "max_fork_bytes":2147483647,"max_name_bytes":255,"name_encoding":"Mac Roman",
                    "compressed":false,"payload_checksum":false,"finder_metadata":false});
            }
            if f.kind == Kind::Cpt {
                row["profile"] = json!({"read":["rle8182","lzh+rle8182"],"write":["rle8182"],"flat":false,
                    "max_write_name_bytes":31,"name_encoding":"Mac Roman","max_file_bytes":67108864,
                    "max_archive_bytes":268435456,"max_entries":65535,"encrypted":false,
                    "resource_fork_suffix":".rsrc","write_resource_fork":true,"cpt_resource_forks":true,
                    "pair_by_default":false,"empty_forks_allowed_in_pair":false,"max_total_path_bytes":8388608});
            }
            if f.kind == Kind::MacBinary {
                row["profile"] = json!({"read":["I","II","III"],"write":"III","max_write_name_bytes":31,
                    "max_fork_bytes":2147483647,
                    "name_encoding":"Mac Roman","resource_fork_suffix":".rsrc","payload_checksum":false});
            }
            if matches!(f.kind, Kind::MacBinary | Kind::BinHex) {
                row["profile"]["optional_explicit_pair"] = json!(true);
                row["profile"]["empty_resource_allowed"] = json!(false);
            }
            if f.kind == Kind::Sit {
                row["profile"] = json!({"read_classic":[0,1,2,3,13,14],"read_contiguous_v5":[0,13,14,15],
                    "write_classic":[0,1,3],"name_encoding":"Mac Roman","max_write_name_bytes":31,
                    "max_fork_bytes":67108864,"resource_fork_suffix":".rsrc","encrypted":false});
            }
            if let Some(spt) = f.floppy_sectors_per_track() {
                row["profile"] = json!({"filesystem":"FAT12","sector_bytes":512,
                    "write_image_bytes":80*2*512*u32::from(spt),
                    "write_sectors_per_track":spt,
                    "write_heads":2, "write_cylinders":80});
            }
            if f.kind == Kind::Edsk {
                row["profile"]["write_layouts"] = json!({"edsk":"extended","dsk":"standard"});
                row["profile"]["read_filesystems"] =
                    json!(["FAT12", "AMSDOS Data", "Spectrum +3DOS type 0"]);
                row["profile"]["cpm"] = json!({"user":0,"headers":"preserved","headerless_record_bytes":128,"write":false});
                row["profile"]["compressed"] = json!(false);
            }
            if f.kind == Kind::Td0 {
                row["profile"]["advanced_lzhuf"] = json!(true);
                row["profile"]["levels"] =
                    json!({"0":"raw","1":"pair RLE","6":"mixed RLE","9":"mixed RLE + LZHUF"});
                row["profile"]["default_level"] = json!(6);
                row["profile"]["max_decoded_body_bytes"] = json!(4 << 20);
            }
            rows.push(row);
        }
        json!({"version":env!("CARGO_PKG_VERSION"),"allow_write":self.write,"passwords":false,
            "max_entries":ar::MAX_FILES,"max_unpacked_bytes":ar::MAX_BYTES,
            "formats":rows})
    }

    // Reject links at every component, including Windows junctions. The root
    // must be private to the operator: pathname checks cannot prevent local
    // processes from concurrently replacing files.
    fn resolve(&self, raw: &str, output: bool) -> Result<PathBuf> {
        let relative = ar::portable(raw)?;
        let mut path = self.root.clone();
        let mut parts = relative.split('/').peekable();
        while let Some(piece) = parts.next() {
            path.push(piece);
            if parts.peek().is_none() && output {
                return match fs::symlink_metadata(&path) {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(path),
                    Err(_) => Err(fail("unavailable_path")),
                    Ok(_) => Err(fail("output_exists")),
                };
            }
            let meta = fs::symlink_metadata(&path).map_err(|_| fail("unavailable_path"))?;
            #[cfg(windows)]
            if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
                return Err(fail("unsafe_path_or_entry"));
            }
            if !(meta.is_dir() || meta.is_file()) || (parts.peek().is_some() && !meta.is_dir()) {
                return Err(fail("unsafe_path_or_entry"));
            }
        }
        Ok(path)
    }
    fn relative(&self, path: &Path) -> Result<String> {
        Ok(path
            .strip_prefix(&self.root)
            .map_err(|_| fail("unsafe_path_or_entry"))?
            .to_str()
            .ok_or_else(|| fail("invalid_name"))?
            .replace('\\', "/"))
    }
    fn read(
        &self,
        name: &str,
        snapshot: Option<usize>,
        p: &Progress,
    ) -> Result<(PathBuf, ar::Catalog)> {
        let path = self.resolve(name, false)?;
        if !path.is_file() {
            return Err(fail("file_required"));
        }
        let catalog = ar::inspect_snapshot(&path, "", snapshot, p)?;
        Ok((path, catalog))
    }
    pub fn inspect(&self, q: Inspect, p: &Progress) -> Result {
        let start = q.offset.unwrap_or(0);
        let limit = q.limit.unwrap_or(50);
        if !(1..=100).contains(&limit) {
            return Err(fail("invalid_page"));
        }
        let (_, catalog) = self.read(&q.archive, q.snapshot, p)?;
        let offset = q.history_offset.unwrap_or(0);
        let count = catalog.history.len();
        if offset > count || (count == 0 && q.history_offset.is_some()) {
            return Err(fail("invalid_page"));
        }
        let history: Vec<_> = catalog
            .history
            .iter()
            .enumerate()
            .skip(offset)
            .take(100)
            .map(|(i, date)| json!({"snapshot":i+1,"utc":date.to_string()}))
            .collect();
        let after = offset + history.len();
        let total = catalog.entries.len();
        if start > total {
            return Err(fail("invalid_page"));
        }
        let mut rows = vec![];
        let mut bytes = 0;
        for e in catalog.entries.iter().skip(start).take(limit) {
            bytes += e.name.len();
            if bytes > 64 * 1024 {
                if rows.is_empty() {
                    return Err(fail("entry_name_too_long"));
                }
                break;
            }
            rows.push(json!({"name":e.name,"directory":e.dir,"size":e.size,"packed":e.packed,"encrypted":e.encrypted}));
        }
        let next = start + rows.len();
        Ok(
            json!({"entries":rows,"entry_count":total,"unpacked_bytes":catalog.size,
            "history":history,"snapshot":catalog.snapshot,"snapshot_count":count,
            "next_history_offset":(after<count).then_some(after),
            "volumes":catalog.volumes,"next_offset":(next<total).then_some(next)}),
        )
    }
    pub fn test(&self, q: Test, p: &Progress) -> Result {
        let (path, cat) = self.read(&q.archive, q.snapshot, p)?;
        ar::unpack(&path, &cat, "", &HashSet::new(), None, p)?;
        Ok(
            json!({"read_complete":true,"snapshot":cat.snapshot,"entry_count":cat.entries.len(),"unpacked_bytes":cat.size,"volumes":cat.volumes}),
        )
    }
    pub fn extract(&self, q: Extract, p: &Progress) -> Result {
        if !self.write {
            return Err(fail("read_only"));
        }
        if q.all != q.entries.is_empty() {
            return Err(fail("specify_all_or_entries"));
        }
        let parent = match q.parent.as_deref() {
            None | Some(".") => self.root.clone(),
            Some(name) => self.resolve(name, false)?,
        };
        if !parent.is_dir() {
            return Err(fail("directory_required"));
        }
        let (path, cat) = self.read(&q.archive, q.snapshot, p)?;
        let selection: HashSet<_> = q.entries.into_iter().collect();
        let matched = cat
            .entries
            .iter()
            .filter(|e| selection.contains(&e.name))
            .count();
        if matched != selection.len() {
            return Err(fail("unknown_entry"));
        }
        let mut count = 0;
        let mut bytes = 0;
        for e in &cat.entries {
            if ar::selected(&e.name, &selection) {
                count += 1;
                bytes += e.size;
            }
        }
        let dir = ar::unpack(&path, &cat, "", &selection, Some(&parent), p)?
            .ok_or_else(|| fail("no_output"))?;
        Ok(
            json!({"directory":self.relative(&dir)?,"snapshot":cat.snapshot,"entry_count":count,"unpacked_bytes":bytes}),
        )
    }
    pub fn create(&self, q: Create, p: &Progress) -> Result {
        if !self.write {
            return Err(fail("read_only"));
        }
        let dest = self.resolve(&q.output, true)?;
        let fmt = ar::format(&dest)
            .filter(|f| f.writable() && f.matches(&dest))
            .ok_or_else(|| fail("unsupported_output"))?;
        if q.inputs.is_empty() || q.inputs.len() > ar::MAX_FILES {
            return Err(fail("invalid_inputs"));
        }
        if q.level
            .is_some_and(|v| !fmt.levels() || !matches!(v, 0 | 1 | 6 | 9))
        {
            return Err(fail("invalid_level"));
        }
        if q.atr_layout.is_some() && fmt.kind != Kind::Atr {
            return Err(fail("invalid_atr_format"));
        }
        if q.ha_hsc && (fmt.kind != Kind::Ha || q.level.is_some()) {
            return Err(fail("invalid_ha_hsc"));
        }
        if q.cpt_resource_forks && fmt.kind != Kind::Cpt {
            return Err(fail("invalid_cpt_resource_forks"));
        }
        let mode = q.split.unwrap_or(Split::Auto);
        if q.split.is_some() && q.part_bytes.is_none()
            || matches!(mode, Split::Z01 | Split::Zip64) && fmt.kind != Kind::Zip
            || matches!(mode, Split::Pna) && fmt.kind != Kind::Pna
        {
            return Err(fail("invalid_split"));
        }
        let inputs = q
            .inputs
            .iter()
            .map(|s| self.resolve(s, false))
            .collect::<Result<Vec<_>>>()?;
        let level = q.level.unwrap_or(6);
        let mut manifest = None;
        let paths = if q.journal || q.previous.is_some() {
            if !q.journal || fmt.kind != Kind::Zpaq || q.solid || q.part_bytes.is_some() {
                return Err(fail("invalid_journal"));
            }
            let previous = q
                .previous
                .as_deref()
                .map(|s| self.resolve(s, false))
                .transpose()?;
            ar::create_zpaq_journal(&inputs, &dest, previous.as_deref(), p)?;
            vec![dest]
        } else if let (Split::Pna, Some(n)) = (mode, q.part_bytes) {
            ar::create_split_pna(&inputs, &dest, n, q.solid, p)?
        } else if q.solid {
            if fmt.kind != Kind::Pna {
                return Err(fail("invalid_solid_format"));
            }
            if q.part_bytes.is_some() {
                manifest = Some(format!("{}.parts.json", self.relative(&dest)?));
            }
            ar::create_solid_pna(&inputs, &dest, q.part_bytes, p)?
        } else if q.cpt_resource_forks {
            if q.part_bytes.is_some() {
                manifest = Some(format!("{}.parts.json", self.relative(&dest)?));
            }
            ar::create_cpt_forks(&inputs, &dest, q.part_bytes, p)?
        } else if q.ha_hsc {
            if q.part_bytes.is_some() {
                manifest = Some(format!("{}.parts.json", self.relative(&dest)?));
            }
            ar::create_ha_hsc(&inputs, &dest, q.part_bytes, p)?
        } else if let Some(layout) = q.atr_layout {
            if q.part_bytes.is_some() {
                manifest = Some(format!("{}.parts.json", self.relative(&dest)?));
            }
            let layout = match layout {
                AtrLayout::Auto => ar::AtrLayout::Auto,
                AtrLayout::Dos20s => ar::AtrLayout::Dos20s,
                AtrLayout::Dos25 => ar::AtrLayout::Dos25,
                AtrLayout::Dos20d => ar::AtrLayout::Dos20d,
            };
            ar::create_atr(&inputs, &dest, layout, q.part_bytes, p)?
        } else if let Some(n) = q.part_bytes {
            let writer = match mode {
                Split::Auto => {
                    if !matches!(fmt.kind, Kind::Rar | Kind::Swm) {
                        manifest = Some(format!("{}.parts.json", self.relative(&dest)?));
                    }
                    ar::create_volumes
                }
                Split::Z01 => ar::create_split_zip,
                Split::Zip64 => ar::create_split_zip64,
                Split::Pna => return Err(fail("invalid_split")),
            };
            writer(&inputs, &dest, level, "", n, p)?
        } else {
            ar::create(&inputs, &dest, level, "", p)?;
            vec![dest]
        };
        let open = paths.first().ok_or_else(|| fail("no_output"))?;
        let last = paths.last().ok_or_else(|| fail("no_output"))?;
        Ok(
            json!({"open_path":self.relative(open)?,"volumes":paths.len(),
            "last_path":self.relative(last)?,"manifest":manifest}),
        )
    }
}
