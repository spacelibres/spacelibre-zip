use super::*;

// Shell associations are by terminal extension. E.g. tar.gz and cpio.gz
// share .gz, but the reader still receives the complete original filename.
#[cfg(any(test, windows, target_os = "macos"))]
fn extensions() -> std::collections::BTreeSet<String> {
    spacelibre_zip::archive::extensions()
        .into_iter()
        .map(|name| name.rsplit('.').next().unwrap().to_ascii_lowercase())
        .collect()
}

// An optional desktop shortcut must never prevent an update on a redirected,
// read-only or missing desktop. Respect removal after the first installation.
fn desktop(base: &Path, dest: &Path, create: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    let marker = base.join("desktop-shortcut-v1");
    match dest.symlink_metadata() {
        Ok(meta) if meta.is_dir() => return Ok(()),
        Ok(_) => (),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if marker.try_exists()? {
                return Ok(());
            }
        }
        Err(e) => return Err(e),
    }
    create()?;
    if !marker.try_exists()? {
        fs::File::create_new(marker)?;
    }
    Ok(())
}

#[test]
fn shell_suffixes_cover_the_reader() {
    let names = extensions();
    assert!(names.len() >= 176);
    for ext in spacelibre_zip::archive::extensions() {
        assert!(names.contains(&ext.rsplit('.').next().unwrap().to_ascii_lowercase()));
    }
    for ext in [
        "zip", "z", "7z", "rar", "001", "glb", "iso", "tgz", "vrm", "docx",
    ] {
        assert!(names.contains(ext));
    }
    assert!(
        names
            .iter()
            .all(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric()))
    );
}

#[test]
fn deleted_desktop_link_stays_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("desktop");
    desktop(dir.path(), &file, || fs::write(&file, "1")).unwrap();
    desktop(dir.path(), &file, || fs::write(&file, "2")).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "2");
    fs::remove_file(&file).unwrap();
    desktop(dir.path(), &file, || panic!("deleted")).unwrap();
}

#[cfg(windows)]
pub(crate) mod win {
    use super::*;
    use windows::{
        Win32::{System::Com::*, UI::Shell::*},
        core::{HSTRING, Interface},
    };
    use windows_registry::{CURRENT_USER, Key as Registry};

    fn verb(root: &Registry, exe: &Path, label: &str) -> io::Result<()> {
        let path = exe.to_str().ok_or_else(invalid)?;
        for class in ["*", "Directory"] {
            let key = root
                .create(format!(r"{class}\shell\SpaceLibreZIP.Compress"))
                .map_err(io::Error::other)?;
            key.set_string("", label).map_err(io::Error::other)?;
            key.set_string("Icon", format!("\"{path}\",0"))
                .map_err(io::Error::other)?;
            key.set_string("MultiSelectModel", "Single")
                .map_err(io::Error::other)?;
            key.create("command")
                .and_then(|k| k.set_string("", format!("\"{path}\" --quick-zip \"%1\"")))
                .map_err(io::Error::other)?;
        }
        // An ISO-specific verb opens the archive browser. It neither replaces
        // the default association nor passes an elevation or write argument.
        let iso = root
            .create(r"SystemFileAssociations\.iso\shell\SpaceLibreZIP.ISO")
            .map_err(io::Error::other)?;
        iso.set_string("", "SpaceLibre ZIP · ISO / USB…")
            .map_err(io::Error::other)?;
        iso.set_string("Icon", format!("\"{path}\",0"))
            .map_err(io::Error::other)?;
        iso.set_string("MultiSelectModel", "Single")
            .map_err(io::Error::other)?;
        iso.create("command")
            .and_then(|k| k.set_string("", format!("\"{path}\" \"%1\"")))
            .map_err(io::Error::other)?;
        Ok(())
    }
    const APP: &str = "SpaceLibre ZIP";
    const CAPS: &str = r"Software\SpaceLibreZIP\Capabilities";

    fn associations(user: &Registry, exe: &str) -> windows_registry::Result<()> {
        let classes = user.create(r"Software\Classes")?;
        let caps = user.create(CAPS)?;
        let icon = format!("\"{exe}\",0");
        let document = format!("\"{exe}\",1");
        let open = format!("\"{exe}\" \"%1\"");
        caps.set_string("ApplicationName", APP)?;
        caps.set_string(
            "ApplicationDescription",
            "SpaceLibre ZIP · ZIP, 7Z, RAR, ISO, GLB",
        )?;
        caps.set_string("ApplicationIcon", &icon)?;
        let types = caps.create("FileAssociations")?;
        let app = classes.create(r"Applications\spacelibre-zip.exe")?;
        app.set_string("FriendlyAppName", APP)?;
        app.create("DefaultIcon")?.set_string("", &icon)?;
        app.create(r"shell\open\command")?.set_string("", &open)?;
        let supported = app.create("SupportedTypes")?;
        for ext in extensions() {
            let id = format!("SpaceLibreZIP.{ext}");
            let prog = classes.create(&id)?;
            prog.set_string("", format!("{} · {APP}", ext.to_ascii_uppercase()))?;
            prog.create("DefaultIcon")?.set_string("", &document)?;
            prog.create(r"shell\open\command")?.set_string("", &open)?;
            let suffix = format!(".{ext}");
            types.set_string(&suffix, &id)?;
            supported.set_string(&suffix, "")?;
            // Only advertise the handler. UserChoice and other applications'
            // default values are controlled by Windows, including on update.
            classes
                .create(format!(r"{suffix}\OpenWithProgids"))?
                .set_bytes(&id, windows_registry::Type::Other(0), &[])?;
        }
        user.create(r"Software\RegisteredApplications")?
            .set_string(APP, CAPS)
    }

    pub(crate) fn defaults() -> io::Result<()> {
        use windows::{Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL, core::w};
        let result = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                w!("ms-settings:defaultapps?registeredAppUser=SpaceLibre%20ZIP"),
                None,
                None,
                SW_SHOWNORMAL,
            )
        };
        if result.0 as usize <= 32 {
            return Err(io::Error::other("ms-settings:defaultapps"));
        }
        Ok(())
    }

    // Ask the shell to expand its stored path. Raw path data may contain short
    // names or environment variables, and the .lnk encoding is not fixed.
    fn link_target(shell: &IShellLinkW, link: &Path) -> windows::core::Result<PathBuf> {
        use std::os::windows::ffi::OsStringExt;
        let persist: IPersistFile = shell.cast()?;
        let mut buf = vec![0u16; 32768];
        unsafe {
            persist.Load(&HSTRING::from(link.as_os_str()), STGM_READ)?;
            shell.GetPath(&mut buf, std::ptr::null_mut(), 0)?;
        }
        let n = buf.iter().position(|x| *x == 0).unwrap_or(buf.len());
        Ok(std::ffi::OsString::from_wide(&buf[..n]).into())
    }

    fn our_link(target: &Path, base: &Path) -> bool {
        let Some(parent) = target.ancestors().nth(3) else {
            return false;
        };
        let Ok(expected) = base.canonicalize() else {
            return false;
        };
        target.ends_with(r"bin\spacelibre-zip.exe")
            && parent.canonicalize().is_ok_and(|actual| actual == expected)
    }

    fn shortcut(exe: &Path, link: &Path, owned: Option<&Path>) -> windows::core::Result<()> {
        // Use the Shell Link API. No command interpreter processes user paths.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let result = (|| {
                let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                let persist: IPersistFile = shell.cast()?;
                if let Some(base) = owned
                    && let Ok(meta) = link.symlink_metadata()
                {
                    if !meta.is_file() {
                        return Ok(());
                    }
                    if !our_link(&link_target(&shell, link)?, base) {
                        return Ok(());
                    }
                    shell.SetArguments(windows::core::w!(""))?;
                }
                let path = HSTRING::from(exe.as_os_str());
                shell.SetPath(&path)?;
                shell.SetIconLocation(&path, 0)?;
                persist.Save(&HSTRING::from(link.as_os_str()), true)
            })();
            CoUninitialize();
            result
        }
    }
    pub(super) fn register(exe: &Path, lang: Lang) -> io::Result<()> {
        let programs = dirs::config_dir()
            .ok_or_else(invalid)?
            .join(r"Microsoft\Windows\Start Menu\Programs");
        fs::create_dir_all(&programs)?;
        shortcut(exe, &programs.join("SpaceLibre ZIP.lnk"), None).map_err(io::Error::other)?;
        let classes = CURRENT_USER
            .create(r"Software\Classes")
            .map_err(io::Error::other)?;
        verb(&classes, exe, lang.t(Key::QuickZip))?;
        associations(CURRENT_USER, exe.to_str().ok_or_else(invalid)?).map_err(io::Error::other)?;
        if let Some(dir) = dirs::desktop_dir() {
            let base = root()?;
            let link = dir.join("SpaceLibre ZIP.lnk");
            let _ = desktop(&base, &link, || {
                shortcut(exe, &link, Some(&base)).map_err(io::Error::other)
            });
        }
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
        Ok(())
    }
    #[test]
    fn scoped_windows_shell() {
        let key = format!(r"Software\SpaceLibreZIP-Test-{}", std::process::id());
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("试 验 & 1.exe");
        fs::write(&exe, b"").unwrap();
        let link = dir.path().join("sample.lnk");
        shortcut(&exe, &link, None).unwrap();
        assert!(link.metadata().unwrap().len() > 76);
        let original = fs::read(&link).unwrap();
        let base = dir.path().join("installed");
        let old = executable(&base, "0.1.64");
        let new = executable(&base, VERSION);
        for file in [&old, &new] {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "").unwrap();
        }
        shortcut(&new, &link, Some(&base)).unwrap();
        assert_eq!(fs::read(&link).unwrap(), original, "unrelated link");
        let ours = dir.path().join("SpaceLibre ZIP.lnk");
        shortcut(&old, &ours, Some(&base)).unwrap();
        shortcut(&new, &ours, Some(&base)).unwrap();
        assert!(our_link(&new, &dir.path().join("INSTALLED")));
        assert!(!our_link(&new, dir.path()));
        let target = unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            let shell: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            let result = link_target(&shell, &ours);
            drop(shell);
            CoUninitialize();
            result.unwrap()
        };
        assert_eq!(target.canonicalize().unwrap(), new.canonicalize().unwrap());
        let test = CURRENT_USER.create(&key).unwrap();
        let previous = test.create(r"Software\Classes\.zip").unwrap();
        previous.set_string("", "Other.App").unwrap();
        associations(&test, "C:\\old.exe").unwrap();
        associations(&test, exe.to_str().unwrap()).unwrap();
        assert_eq!(previous.get_string("").unwrap(), "Other.App");
        assert!(
            test.open(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts")
                .is_err()
        );
        let caps = test
            .open(r"Software\RegisteredApplications")
            .unwrap()
            .get_string(APP)
            .unwrap();
        let caps = test.open(caps).unwrap();
        let mark = format!("\"{}\",0", exe.display());
        assert_eq!(caps.get_string("ApplicationIcon").unwrap(), mark);
        assert_eq!(
            test.open(r"Software\Classes\Applications\spacelibre-zip.exe\DefaultIcon")
                .unwrap()
                .get_string("")
                .unwrap(),
            mark
        );
        let types = caps.open("FileAssociations").unwrap();
        for ext in extensions() {
            let id = types.get_string(format!(".{ext}")).unwrap();
            let prog = test.open(format!(r"Software\Classes\{id}")).unwrap();
            assert_eq!(
                prog.open("DefaultIcon").unwrap().get_string("").unwrap(),
                format!("\"{}\",1", exe.display())
            );
            assert_eq!(
                prog.open(r"shell\open\command")
                    .unwrap()
                    .get_string("")
                    .unwrap(),
                format!("\"{}\" \"%1\"", exe.display())
            );
            test.open(format!(r"Software\Classes\.{ext}\OpenWithProgids"))
                .unwrap()
                .get_type(id)
                .unwrap();
        }
        for &lang in Lang::ALL {
            let label = lang.t(Key::QuickZip);
            verb(&test, &exe, label).unwrap();
            for class in ["*", "Directory"] {
                let value = test
                    .open(format!(r"{class}\shell\SpaceLibreZIP.Compress"))
                    .unwrap()
                    .get_string("")
                    .unwrap();
                assert_eq!(value, label);
            }
        }
        for class in ["*", "Directory"] {
            let value = test
                .open(format!(r"{class}\shell\SpaceLibreZIP.Compress\command"))
                .unwrap()
                .get_string("")
                .unwrap();
            assert_eq!(value, format!("\"{}\" --quick-zip \"%1\"", exe.display()));
        }
        let command = test
            .open(r"SystemFileAssociations\.iso\shell\SpaceLibreZIP.ISO\command")
            .unwrap()
            .get_string("")
            .unwrap();
        assert_eq!(command, format!("\"{}\" \"%1\"", exe.display()));
        drop(test);
        CURRENT_USER.remove_tree(&key).unwrap();
    }
}
#[cfg(windows)]
pub(super) fn register(exe: &Path, lang: Lang) -> io::Result<()> {
    win::register(exe, lang)
}

#[cfg(unix)]
fn link(src: &Path, dest: &Path) -> io::Result<()> {
    let parent = dest.parent().ok_or_else(invalid)?;
    fs::create_dir_all(parent)?;
    if let Ok(meta) = dest.symlink_metadata()
        && (!meta.is_symlink() || !fs::read_link(dest)?.starts_with(root()?))
    {
        return Err(invalid());
    }
    let temp = tempfile::tempdir_in(parent)?;
    let shortcut = temp.path().join("shortcut");
    std::os::unix::fs::symlink(src, &shortcut)?;
    fs::rename(shortcut, dest)
}
#[cfg(target_os = "linux")]
#[path = "mime.rs"]
pub(crate) mod mime;
#[cfg(target_os = "linux")]
pub(super) fn register(exe: &Path, lang: Lang) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let data = dirs::data_dir().ok_or_else(invalid)?;
    let path = exe.to_str().ok_or_else(invalid)?;
    if path.contains(['\n', '\r']) {
        return Err(invalid());
    }
    let quoted = path
        .replace('\\', r"\\\\")
        .replace('"', "\\\\\"")
        .replace('$', r"\\$")
        .replace('`', r"\\`")
        .replace('%', "%%");
    let app = data.join("applications/spacelibre-zip.desktop");
    let action = data.join("kio/servicemenus/spacelibre-zip.desktop");
    fs::create_dir_all(app.parent().unwrap())?;
    fs::create_dir_all(action.parent().unwrap())?;
    let mime_types = mime::install(&data)?;
    fs::write(
        &app,
        format!(
            "[Desktop Entry]\nType=Application\nName=SpaceLibre ZIP\nCategories=Utility;Archiving;\nMimeType={mime_types};\nExec=\"{quoted}\" %F\nIcon=spacelibre-zip\nTerminal=false\n"
        ),
    )?;
    fs::write(
        &action,
        format!(
            "[Desktop Entry]\nType=Service\nMimeType=all/all;inode/directory;\nActions=QuickZip;\nX-KDE-Priority=TopLevel\n[Desktop Action QuickZip]\nName={}\nIcon=spacelibre-zip\nExec=\"{quoted}\" --quick-zip %F\n",
            lang.t(Key::QuickZip)
        ),
    )?;
    fs::set_permissions(&app, fs::Permissions::from_mode(0o755))?;
    let _ = Command::new("/usr/bin/update-desktop-database")
        .arg(data.join("applications"))
        .status();
    if let Some(dir) =
        dirs::desktop_dir().filter(|d| d.is_dir() && Some(d) != dirs::home_dir().as_ref())
    {
        let dest = dir.join("spacelibre-zip.desktop");
        let _ = desktop(&root()?, &dest, || std::os::unix::fs::symlink(&app, &dest));
    }
    fs::set_permissions(action, fs::Permissions::from_mode(0o755))?;
    link(exe, &data.join("nautilus/scripts/SpaceLibre ZIP"))
}
#[cfg(any(target_os = "macos", test))]
pub(super) fn plist(version: &str) -> String {
    let types: String = extensions()
        .iter()
        .map(|s| format!("<string>{s}</string>"))
        .collect();
    include_str!("Info.plist")
        .replace("@VERSION@", version)
        .replace("<!-- extensions -->", &types)
}

#[test]
fn mac_document_types() {
    let xml = plist(VERSION);
    assert!(xml.contains("<key>CFBundleIconFile</key><string>SpaceLibre.icns</string>"));
    assert!(xml.contains("<key>CFBundleTypeIconFile</key><string>Archive.icns</string>"));
    let parsed = roxmltree::Document::parse(&xml[xml.find("<plist ").unwrap()..]).unwrap();
    let types = parsed
        .descendants()
        .find(|n| n.text() == Some("CFBundleTypeExtensions") && n.is_element())
        .unwrap()
        .next_sibling_element()
        .unwrap();
    assert_eq!(
        types.children().filter(|n| n.is_element()).count(),
        extensions().len()
    );
}

#[cfg(target_os = "macos")]
pub(super) fn register(exe: &Path, lang: Lang) -> io::Result<()> {
    let home = dirs::home_dir().ok_or_else(invalid)?;
    let app = exe.ancestors().nth(3).ok_or_else(invalid)?;
    // Earlier updaters staged a bundle without document types or a Finder icon.
    let contents = app.join("Contents");
    let version = app
        .parent()
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_prefix('v'))
        .ok_or_else(invalid)?;
    super::version(version)?;
    let info = plist(version);
    if fs::read_to_string(contents.join("Info.plist"))? != info {
        let mut tmp = tempfile::NamedTempFile::new_in(&contents)?;
        tmp.write_all(info.as_bytes())?;
        tmp.persist(contents.join("Info.plist"))
            .map_err(|e| e.error)?;
    }
    let resources = contents.join("Resources");
    fs::create_dir_all(&resources)?;
    for (name, bytes) in [
        (
            "SpaceLibre.icns",
            include_bytes!(concat!(env!("OUT_DIR"), "/desktop.icns")).as_slice(),
        ),
        (
            "Archive.icns",
            include_bytes!(concat!(env!("OUT_DIR"), "/document.icns")).as_slice(),
        ),
    ] {
        let icon = resources.join(name);
        if !icon.try_exists()? {
            let mut tmp = tempfile::NamedTempFile::new_in(&resources)?;
            tmp.write_all(bytes)?;
            tmp.persist_noclobber(icon).map_err(|e| e.error)?;
        }
    }
    link(app, &home.join("Applications/SpaceLibre ZIP.app"))?;
    if let Some(dir) = dirs::desktop_dir().filter(|d| d.is_dir()) {
        let dest = dir.join("SpaceLibre ZIP.app");
        let _ = desktop(&root()?, &dest, || link(app, &dest));
    }
    let _ = Command::new("/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister").arg("-f").arg(app).status();
    // Finder passes the selection to the Rust program via an Automator service.
    let service = home.join("Library/Services/SpaceLibre ZIP.workflow/Contents");
    fs::create_dir_all(&service)?;
    let command = exe
        .to_str()
        .ok_or_else(invalid)?
        .replace('\'', "'\\''")
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    fs::write(
        service.join("document.wflow"),
        include_str!("document.wflow").replace("@APP@", &command),
    )?;
    fs::write(
        service.join("Info.plist"),
        include_str!("Service.plist").replace("SpaceLibre ZIP", lang.t(Key::QuickZip)),
    )
}
