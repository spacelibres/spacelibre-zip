//! Independent test process. No dependency on the SpaceLibre implementation.
use newtua_mac::applesingle::AppleSingleArchive;
use std::{env, fs};

fn main() {
    let mut args = env::args_os().skip(1);
    let archive = AppleSingleArchive::open(fs::File::open(args.next().unwrap()).unwrap()).unwrap();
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
}
