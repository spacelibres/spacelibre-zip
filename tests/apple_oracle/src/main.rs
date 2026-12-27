//! Independent test process. No dependency on the SpaceLibre implementation.
use newtua_mac::applesingle::AppleSingleArchive;
use newtua_mac::{binhex::BinHexArchive, macbinary::MacBinaryArchive};
use std::{env, fs};

fn main() {
    let mut args = env::args_os().skip(1);
    let path = std::path::PathBuf::from(args.next().unwrap());
    let file = fs::File::open(&path).unwrap();
    if path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("cpt"))
    {
        let raw = fs::read(&path).unwrap();
        let bytes = if raw[0] == 0 {
            &raw[128..128 + u32::from_be_bytes(raw[83..87].try_into().unwrap()) as usize]
        } else {
            &raw[..]
        };
        let archive = newtua_mac::compactpro::CompactProArchive::open(bytes).unwrap();
        let dest = std::path::PathBuf::from(args.next().unwrap());
        for (i, e) in archive.entries().iter().enumerate() {
            let mut output = Vec::new();
            if !e.is_directory() {
                archive.read_entry(i, &mut output).unwrap();
            }
            fs::write(dest.join(i.to_string()), output).unwrap();
            println!(
                "{} {} {:?}",
                e.is_directory(),
                e.is_resource_fork(),
                e.name()
            );
        }
        return;
    }
    macro_rules! extract {
        ($reader:ty) => {{
            let archive = <$reader>::open(file).unwrap();
            let mut found = [false; 2];
            for (i, entry) in archive.entries().iter().enumerate() {
                let mut bytes = Vec::new();
                archive.read_entry(i, &mut bytes).unwrap();
                let index = usize::from(entry.is_resource_fork());
                assert!(!found[index]);
                found[index] = true;
                fs::write(args.next().unwrap(), bytes).unwrap();
                println!("{index}");
            }
        }};
    }
    match path.extension().and_then(|x| x.to_str()) {
        Some("macbin") => extract!(MacBinaryArchive),
        Some("hqx") => extract!(BinHexArchive),
        _ => extract!(AppleSingleArchive),
    }
}
