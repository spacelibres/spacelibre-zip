use super::*;

#[cfg(windows)]
mod win {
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
    fn shortcut(exe: &Path, link: &Path) -> windows::core::Result<()> {
        // Use the Shell Link API. No command interpreter processes user paths.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let result = (|| {
                let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                shell.SetPath(&HSTRING::from(exe.as_os_str()))?;
                let persist: IPersistFile = shell.cast()?;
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
        shortcut(exe, &programs.join("SpaceLibre ZIP.lnk")).map_err(io::Error::other)?;
        let classes = CURRENT_USER
            .create(r"Software\Classes")
            .map_err(io::Error::other)?;
        verb(&classes, exe, lang.t(Key::QuickZip))?;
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
        shortcut(&exe, &link).unwrap();
        assert!(link.metadata().unwrap().len() > 76);
        let test = CURRENT_USER.create(&key).unwrap();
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
    fs::write(
        app,
        format!(
            "[Desktop Entry]\nType=Application\nName=SpaceLibre ZIP\nCategories=Utility;Archiving;\nMimeType=application/x-cd-image;\nExec=\"{quoted}\" %F\nIcon=package-x-generic\nTerminal=false\n"
        ),
    )?;
    fs::write(
        &action,
        format!(
            "[Desktop Entry]\nType=Service\nMimeType=all/all;inode/directory;\nActions=QuickZip;\nX-KDE-Priority=TopLevel\n[Desktop Action QuickZip]\nName={}\nIcon=package-x-generic\nExec=\"{quoted}\" --quick-zip %F\n",
            lang.t(Key::QuickZip)
        ),
    )?;
    fs::set_permissions(action, fs::Permissions::from_mode(0o755))?;
    link(exe, &data.join("nautilus/scripts/SpaceLibre ZIP"))
}
#[cfg(target_os = "macos")]
pub(super) fn register(exe: &Path, lang: Lang) -> io::Result<()> {
    let home = dirs::home_dir().ok_or_else(invalid)?;
    let app = exe.ancestors().nth(3).ok_or_else(invalid)?;
    link(app, &home.join("Applications/SpaceLibre ZIP.app"))?;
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
