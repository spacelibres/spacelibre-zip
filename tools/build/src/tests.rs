use super::*;

fn fixture(label: &str, f: impl FnOnce(&Path)) {
    let root = env::temp_dir().join(format!(
        "zip-build-{}-{label}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    f(&root);
    fs::remove_dir_all(root).unwrap();
}

fn produce(work: &Path, value: &str) -> io::Result<()> {
    let out = work.join("release");
    fs::create_dir(&out)?;
    for name in NAMES {
        fs::write(binary(&out, name), value)?;
    }
    fs::write(out.join("spacelibre_zip.pdb"), b"unused")?;
    fs::create_dir(out.join("deps"))
}

fn assert_pair(root: &Path, value: &str) {
    let dir = root.join("target/release");
    for name in NAMES {
        assert_eq!(fs::read_to_string(binary(&dir, name)).unwrap(), value);
    }
    assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
    assert_eq!(
        fs::read_dir(root.join("target/.zip-build"))
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn only_latest_pair_and_no_intermediates() {
    fixture("success", |root| {
        for value in ["first", "second"] {
            managed(root, true, |w| produce(w, value)).unwrap();
            assert_pair(root, value);
        }
        managed(root, false, |w| produce(w, "test-only")).unwrap();
        assert_pair(root, "second");
    });
}
#[test]
fn failure_or_partial_output_leaves_last_success() {
    fixture("failure", |root| {
        managed(root, true, |w| produce(w, "old")).unwrap();
        assert!(
            managed(root, true, |w| {
                produce(w, "partial")?;
                Err(io::Error::other("failed build"))
            })
            .is_err()
        );
        assert_pair(root, "old");
        assert!(
            managed(root, true, |w| {
                produce(w, "incomplete")?;
                fs::remove_file(binary(&w.join("release"), NAMES[1]))
            })
            .is_err()
        );
        assert_pair(root, "old");
    });
}
#[test]
fn abandoned_work_is_recovered_and_live_work_is_locked() {
    fixture("interrupt", |root| {
        managed(root, true, |w| produce(w, "old")).unwrap();
        let state = root.join("target/.zip-build");
        let dest = root.join("target/release");
        for name in NAMES {
            fs::copy(binary(&dest, name), binary(&state, name)).unwrap();
        }
        fs::write(state.join("pending"), [1, 1]).unwrap();
        fs::write(binary(&dest, NAMES[0]), "mixed").unwrap();
        fs::create_dir(state.join("work")).unwrap();
        fs::write(state.join("work/stale"), "old").unwrap();
        managed(root, false, |w| {
            assert!(!w.join("stale").exists());
            assert!(managed(root, true, |_| panic!("concurrent build")).is_err());
            assert_eq!(fs::read_to_string(binary(&dest, NAMES[0]))?, "old");
            Ok(())
        })
        .unwrap();
        assert_pair(root, "old");
    });
}
#[test]
fn never_claim_unmanaged_directory() {
    fixture("unowned", |root| {
        let work = root.join("target/.zip-build/work");
        fs::create_dir_all(&work).unwrap();
        fs::write(work.join("data"), "keep").unwrap();
        assert!(managed(root, true, |_| panic!()).is_err());
        assert_eq!(fs::read_to_string(work.join("data")).unwrap(), "keep");
    });
}

#[cfg(unix)]
#[test]
fn refuse_symlinked_scratch() {
    fixture("links", |root| {
        managed(root, true, |w| produce(w, "old")).unwrap();
        let dest = root.join("target/release");
        std::os::unix::fs::symlink(&dest, root.join("target/.zip-build/work")).unwrap();
        assert!(managed(root, true, |_| panic!()).is_err());
        assert!(binary(&dest, NAMES[0]).exists());
    });
}
