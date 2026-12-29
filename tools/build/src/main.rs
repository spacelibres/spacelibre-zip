//! Run from the repository root with "cargo latest [build|check|test|verify]".
//! Never clean the whole target directory: it may also contain user fixtures.
use std::{
    env,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    process::Command,
};

const NAMES: [&str; 2] = ["spacelibre-zip", "spacelibre-zip-mcp"];
const OWNER: &[u8] = b"spacelibre-zip local build v1\n";

fn binary(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}{}", env::consts::EXE_SUFFIX))
}

fn link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    meta.is_symlink()
}

fn directory(path: &Path) -> io::Result<()> {
    if let Err(err) = fs::create_dir(path)
        && err.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(err);
    }
    let meta = path.symlink_metadata()?;
    if link(&meta) || !meta.is_dir() {
        return Err(io::Error::other(format!(
            "unsafe directory: {}",
            path.display()
        )));
    }
    Ok(())
}

fn regular(path: &Path) -> io::Result<bool> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Ok(m) if m.is_file() && !link(&m) => Ok(true),
        Ok(_) => Err(io::Error::other(format!("unsafe file: {}", path.display()))),
        Err(e) => Err(e),
    }
}

// Before replacing either file, save both previous binaries. A failure, or a
// process exit between renames, leaves the rollback marker for the next run.
fn recover(state: &Path, dest: &Path) -> io::Result<()> {
    let pending = state.join("pending");
    if !regular(&pending)? {
        return Ok(());
    }
    let mask = fs::read(&pending)?;
    if mask.len() != 2 || mask.iter().any(|v| *v > 1) {
        return Err(io::Error::other("invalid rollback record"));
    }
    for (i, name) in NAMES.iter().enumerate() {
        let file = binary(dest, name);
        let old = binary(state, name);
        if mask[i] == 1 {
            if !regular(&old)? {
                return Err(io::Error::other("missing previous binary"));
            }
            let tmp = state.join("restore");
            if regular(&tmp)? {
                fs::remove_file(&tmp)?
            }
            fs::copy(old, &tmp)?;
            regular(&file)?;
            fs::rename(tmp, file)?;
        } else if regular(&file)? {
            fs::remove_file(file)?;
        }
    }
    fs::remove_file(pending)
}

fn discard(state: &Path) -> io::Result<()> {
    let work = state.join("work");
    if work.try_exists()? {
        directory(&work)?;
        fs::remove_dir_all(work)?;
    }
    if !regular(&state.join("pending"))? {
        for name in NAMES {
            let file = binary(state, name);
            if regular(&file)? {
                fs::remove_file(file)?
            }
        }
    }
    Ok(())
}

fn publish(state: &Path, dest: &Path) -> io::Result<()> {
    let from = state.join("work/release");
    directory(&from)?;
    let mut mask = [0u8; 2];
    for (i, name) in NAMES.iter().enumerate() {
        let next = binary(&from, name);
        if !regular(&next)? || next.metadata()?.len() == 0 {
            return Err(io::Error::other(format!("missing binary: {name}")));
        }
        let old = binary(dest, name);
        if regular(&old)? {
            fs::copy(&old, binary(state, name))?;
            mask[i] = 1;
        }
    }
    let pending = state.join("pending");
    let record = state.join("work/pending");
    fs::write(&record, mask)?;
    fs::rename(record, &pending)?;
    for name in NAMES {
        fs::rename(binary(&from, name), binary(dest, name))?;
    }
    fs::remove_file(pending)
}

fn managed(
    root: &Path,
    replace: bool,
    job: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let target = root.join("target");
    directory(&target)?;
    let state = target.join(".zip-build");
    let fresh = match fs::create_dir(&state) {
        Ok(()) => true,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => false,
        Err(e) => return Err(e),
    };
    directory(&state)?;
    let owner = state.join("owner");
    if fresh {
        fs::write(&owner, OWNER)?
    }
    if !regular(&owner)? {
        return Err(io::Error::other("unmanaged build directory"));
    }
    let lock = File::options().read(true).write(true).open(owner)?;
    lock.try_lock()
        .map_err(|_| io::Error::other("another managed build is active"))?;
    let mut marker = Vec::new();
    std::io::Read::read_to_end(&mut &lock, &mut marker)?;
    if marker != OWNER {
        return Err(io::Error::other("unmanaged build directory"));
    }
    let dest = target.join("release");
    directory(&dest)?;
    recover(&state, &dest)?;
    discard(&state)?;
    let work = state.join("work");
    fs::create_dir(&work)?;
    let result = job(&work).and_then(|_| {
        if replace {
            publish(&state, &dest)
        } else {
            Ok(())
        }
    });
    let rollback = recover(&state, &dest);
    let cleanup = discard(&state);
    rollback?;
    cleanup?;
    result
}

fn main() -> io::Result<()> {
    let mut args = env::args().skip(1);
    let mode = args.next().unwrap_or_else(|| "build".to_owned());
    let steps: &[&str] = match mode.as_str() {
        "build" => &["build"],
        "test" => &["test"],
        "check" => &["check"],
        "verify" => &["test", "build"],
        _ => {
            return Err(io::Error::other(
                "usage: cargo latest [build|test|check|verify]",
            ));
        }
    };
    if args.next().is_some() {
        return Err(io::Error::other("unexpected arguments"));
    }
    let root = env::current_dir()?;
    if !root.join("tools/build/src/main.rs").is_file() || !root.join("Cargo.lock").is_file() {
        return Err(io::Error::other("run cargo latest from the project root"));
    }
    managed(&root, steps.contains(&"build"), |work| {
        let temp = work.join("tmp");
        fs::create_dir(&temp)?;
        for step in steps {
            let mut cmd = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
            cmd.args([*step, "--release", "--locked"])
                .env("TEMP", &temp)
                .env("TMP", &temp)
                .env("TMPDIR", &temp)
                .env("CARGO_TARGET_DIR", work)
                .env("CARGO_BUILD_BUILD_DIR", work);
            if *step == "build" {
                cmd.arg("--bins");
            }
            if !cmd.status()?.success() {
                return Err(io::Error::other(format!("cargo {step} failed")));
            }
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests;
