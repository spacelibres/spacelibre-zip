//! Same-machine ZIP comparison. Only synthetic inputs under a fresh temporary directory.
#[cfg(not(windows))]
fn main() {
    eprintln!("Run on Windows with the path to 360zip.exe.");
}
#[cfg(windows)]
fn main() {
    win::run()
}
#[cfg(windows)]
mod win {
    use spacelibre_zip::archive::{Progress, create, inspect, unpack};
    use std::{
        env,
        fs::{self, OpenOptions},
        io::{Read, Seek, SeekFrom},
        os::windows::{fs::OpenOptionsExt, io::AsRawHandle, process::CommandExt},
        path::{Path, PathBuf},
        process::{Child, Command},
        thread,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    fn file_count() -> usize {
        static COUNT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        *COUNT.get_or_init(|| {
            let n = env::args_os()
                .nth(3)
                .map(|s| s.to_str().unwrap().parse().unwrap())
                .unwrap_or(16);
            assert!((1..=512).contains(&n));
            n
        })
    }
    const BYTES: usize = 2 << 20;
    fn payload(root: &Path, mixed: bool) {
        fs::create_dir(root).unwrap();
        let mut x = 0x34bc254au32;
        for i in 0..file_count() {
            let mut b = Vec::with_capacity(BYTES + 100);
            while b.len() < BYTES {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                if mixed && i % 2 == 0 {
                    b.extend(x.to_le_bytes());
                } else {
                    b.extend(format!("{{\"station\":{},\"sequence\":{},\"reading\":{},\"active\":true,\"unit\":\"mV\"}}\n",i,x%5000,x%997).bytes());
                }
            }
            fs::write(root.join(format!("sample{i:02}.bin")), &b[..BYTES]).unwrap();
        }
    }
    fn compare(input: &Path, dir: &Path) {
        let extracted = dir.join("data");
        assert_eq!(fs::read_dir(&extracted).unwrap().count(), file_count());
        for item in fs::read_dir(input).unwrap() {
            let f = item.unwrap();
            assert!(
                fs::read(f.path()).unwrap() == fs::read(extracted.join(f.file_name())).unwrap()
            );
        }
    }
    fn memory(c: &Child) -> usize {
        let mut info = PROCESS_MEMORY_COUNTERS::default();
        let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        info.cb = size;
        // SAFETY: the child owns the live process handle, and the API receives an
        // initialized, writable structure whose length matches the declared size.
        if unsafe { GetProcessMemoryInfo(c.as_raw_handle(), &mut info, size) } != 0 {
            info.PeakWorkingSetSize
        } else {
            0
        }
    }
    fn ready(output: &Path, pack: bool) -> bool {
        if pack {
            let Ok(mut f) = OpenOptions::new().read(true).share_mode(0).open(output) else {
                return false;
            };
            let mut footer = [0; 22];
            f.seek(SeekFrom::End(-22)).is_ok()
                && f.read_exact(&mut footer).is_ok()
                && footer.starts_with(b"PK\x05\x06")
        } else {
            let root = output.join("data");
            if !root.is_dir() {
                return false;
            }
            (0..file_count()).rev().all(|i| {
                OpenOptions::new()
                    .read(true)
                    .share_mode(0)
                    .open(root.join(format!("sample{i:02}.bin")))
                    .and_then(|f| f.metadata())
                    .is_ok_and(|m| m.len() == BYTES as u64)
            })
        }
    }
    fn extract(path: &Path, parent: &Path) -> PathBuf {
        let p = Progress::default();
        let cat = inspect(path, "", &p).unwrap();
        unpack(path, &cat, "", &Default::default(), Some(parent), &p)
            .unwrap()
            .unwrap()
    }
    fn measure(exe: &Path, peer: bool, pack: bool, source: &Path, out: &Path) -> (f64, usize, i32) {
        let action = match (peer, pack) {
            (true, true) => "-ar",
            (true, false) => "-X",
            (false, true) => "pack",
            (false, false) => "extract",
        };
        let now = Instant::now();
        let mut child = Command::new(exe)
            .arg(action)
            .arg(source)
            .arg(out)
            .creation_flags(0x08000000)
            .spawn()
            .unwrap();
        let mut peak = 0;
        loop {
            peak = peak.max(memory(&child));
            if ready(out, pack) {
                break;
            }
            if let Some(status) = child.try_wait().unwrap() {
                assert!(
                    (peer || status.success()) && ready(out, pack),
                    "{exe:?} {status} missing {out:?}"
                );
                break;
            }
            assert!(now.elapsed().as_secs() < 120, "timeout {exe:?} {out:?}");
            thread::sleep(Duration::from_millis(2));
        }
        let time = now.elapsed().as_secs_f64() * 1000.;
        let status = child.wait().unwrap();
        let code = status.code().unwrap();
        assert!(status.success() || peer && code == 1, "{exe:?}: {status}");
        peak = peak.max(memory(&child));
        assert!(peak > 0);
        (time, peak, code)
    }
    pub fn run() {
        let args: Vec<_> = env::args_os().collect();
        if args.len() == 4 && args[1] == "pack" {
            create(
                &[PathBuf::from(&args[2])],
                Path::new(&args[3]),
                6,
                "",
                &Progress::default(),
            )
            .unwrap();
            return;
        }
        if args.len() == 4 && args[1] == "extract" {
            let dest = Path::new(&args[3]);
            let actual = extract(Path::new(&args[2]), dest.parent().unwrap());
            assert_eq!(actual, dest);
            return;
        }
        let peer = PathBuf::from(args.get(1).expect("path to 360zip.exe"))
            .canonicalize()
            .unwrap();
        let ours = env::current_exe().unwrap();
        let _ = file_count();
        let reps = args
            .get(2)
            .map(|v| v.to_str().unwrap().parse::<usize>().unwrap())
            .unwrap_or(3);
        println!("dataset,trial,engine,operation,ms,peak_bytes,zip_bytes,input_bytes,exit_code");
        for mixed in [false, true] {
            let root = tempfile::tempdir_in(env::current_dir().unwrap()).unwrap();
            let src = root.path().join("data");
            payload(&src, mixed);
            let zip = root.path().join("common.zip");
            create(
                std::slice::from_ref(&src),
                &zip,
                6,
                "",
                &Progress::default(),
            )
            .unwrap();
            for trial in 0..=reps {
                for ext in [trial % 2 == 0, trial % 2 != 0] {
                    let exe = if ext { &peer } else { &ours };
                    let label = if ext { "360zip" } else { "spacelibre" };
                    let set = if mixed { "mixed" } else { "jsonl" };
                    for pack in [true, false] {
                        let work = tempfile::tempdir_in(root.path()).unwrap();
                        let (action, source, dest) = if pack {
                            ("pack", &src, work.path().join("packed.zip"))
                        } else {
                            ("extract", &zip, work.path().join("common"))
                        };
                        let (time, peak, code) = measure(exe, ext, pack, source, &dest);
                        let size = if pack {
                            compare(&src, &extract(&dest, work.path()));
                            dest.metadata().unwrap().len()
                        } else {
                            compare(&src, &dest);
                            zip.metadata().unwrap().len()
                        };
                        println!(
                            "{set},{trial},{label},{action},{time:.3},{peak},{size},{},{code}",
                            file_count() * BYTES
                        );
                    }
                }
            }
        }
    }
}
