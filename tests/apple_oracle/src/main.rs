//! Independent test process. No dependency on the SpaceLibre implementation.
use newtua_mac::applesingle::AppleSingleArchive;
use newtua_mac::{binhex::BinHexArchive, macbinary::MacBinaryArchive};
use std::{env, fs};

fn main() {
    let mut args = env::args_os().skip(1);
    let path = std::path::PathBuf::from(args.next().unwrap());
    let file = fs::File::open(&path).unwrap();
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
