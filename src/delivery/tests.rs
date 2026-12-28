use super::*;

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn previous_updater_shortcuts_migrate_once_only_in_active_installation() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path();
    let app = executable(base, VERSION);
    fs::create_dir_all(app.parent().unwrap()).unwrap();
    fs::write(&app, "installed").unwrap();
    let portable = base.join("portable");
    fs::write(&portable, "portable").unwrap();
    fs::write(base.join("current"), "0.1.61").unwrap();
    migrate_iso_entry(base, &app, || panic!("inactive version")).unwrap();
    fs::write(base.join("current"), VERSION).unwrap();
    migrate_iso_entry(base, &portable, || panic!("portable")).unwrap();
    assert!(migrate_iso_entry(base, &app, || Err(invalid())).is_err());
    let iso = base.join("iso-command");
    migrate_iso_entry(base, &app, || fs::write(&iso, "ISO")).unwrap();
    assert_eq!(fs::read_to_string(&iso).unwrap(), "ISO");
    fs::remove_file(&iso).unwrap();
    migrate_iso_entry(base, &app, || panic!("already migrated")).unwrap();
}

#[test]
fn child_process() {
    if let Some(flag) = std::env::var_os("SLZIP_TEST_FLAG") {
        fs::write(flag, b"started").unwrap()
    }
}

#[test]
fn activation_launches_once_and_reverts_on_error() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path();
    let marker = base.join("current");
    let shortcut = base.join("shortcut");
    let flag = base.join("flag");
    let install = |v: &str| {
        let exe = executable(base, v);
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
        Ready {
            version: v.into(),
            digest: checksum(&fs::read(&exe).unwrap()),
            exe,
        }
    };
    let register = |exe: &Path| fs::write(&shortcut, exe.to_string_lossy().as_bytes());
    let first = install("1.2.9");
    first
        .activate(base, register, |exe| {
            let result = Command::new(exe)
                .env("SLZIP_TEST_FLAG", &flag)
                .args(["--exact", "delivery::tests::child_process"])
                .output()?;
            assert!(result.status.success());
            Ok(())
        })
        .unwrap();
    assert_eq!(fs::read(&flag).unwrap(), b"started");
    let old = fs::read(&shortcut).unwrap();
    let next = install("1.2.10");
    assert!(next.activate(base, register, |_| Err(invalid())).is_err());
    assert_eq!(fs::read(&shortcut).unwrap(), old);
    assert_eq!(fs::read_to_string(&marker).unwrap(), "1.2.9");
    let damaged = install("1.2.11");
    fs::write(&damaged.exe, b"unexpected change").unwrap();
    assert!(
        damaged
            .activate(base, register, |_| panic!("tampered"))
            .is_err()
    );
    assert!(
        install("1.2.8")
            .activate(base, register, |_| panic!("downgrade"))
            .is_err()
    );
    let guard = lock(base).unwrap();
    assert!(
        install("1.2.12")
            .activate(base, register, |_| panic!("locked"))
            .is_err()
    );
    drop(guard);
    install("1.2.13")
        .activate(base, register, |_| Ok(()))
        .unwrap();
    assert_eq!(fs::read_to_string(&marker).unwrap(), "1.2.13");
    assert_ne!(fs::read(shortcut).unwrap(), old);
}

#[test]
fn busy_desktop_defers_activation() {
    let (tx, rx) = std::sync::mpsc::channel();
    let mut updates = Updater {
        pending: Some(rx),
        ..Updater::empty()
    };
    tx.send(Ok(Event::Staged(Ready {
        exe: "blocked".into(),
        digest: "".into(),
        version: "0.0.1".into(),
    })))
    .unwrap();
    let ctx = eframe::egui::Context::default();
    assert!(!updates.poll(&ctx, false, Lang::En, None).unwrap());
    assert!(updates.waiting());
    assert!(updates.pending.is_none());
    assert!(!updates.poll(&ctx, false, Lang::En, None).unwrap());
}

#[test]
fn invalid_packages_leave_no_installation() {
    let d = tempfile::tempdir().unwrap();
    let payload = b"bad zip".to_vec();
    assert!(Package::verified("1.2.3", payload.clone(), "bad").is_err());
    let sha = checksum(&payload);
    assert!(
        Package::verified("1.2.3", payload, &sha)
            .unwrap()
            .stage(d.path())
            .is_err()
    );
    assert!(!d.path().join("v1.2.3").exists());
    assert!(!d.path().join("current").exists());
}
