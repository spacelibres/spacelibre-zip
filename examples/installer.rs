//! Offline setup. Build after final platform signing with the two pinned digests.
#![cfg_attr(windows, windows_subsystem = "windows")]
#[path = "../src/i18n.rs"]
#[allow(dead_code)]
mod i18n;
use i18n::{Key, Lang};
use spacelibre_zip::archive;
#[path = "../src/delivery/channel.rs"]
#[allow(dead_code)]
mod channel;
#[path = "../src/delivery/setup.rs"]
mod setup;
#[path = "../src/delivery/shell.rs"]
mod shell;
include!("../src/delivery/common.rs");

pub fn install(lang: Lang) -> io::Result<bool> {
    let package = setup::read()?.ok_or_else(invalid)?;
    if rfd::MessageDialog::new()
        .set_title(format!("SpaceLibre ZIP {VERSION}"))
        .set_description({
            let labels = lang.shell_labels();
            let mut prompt = format!("{}\n\n{}", lang.t(Key::Install), labels[1]);
            if cfg!(windows) {
                prompt.push('\n');
                prompt.push_str(labels[2]);
            }
            prompt
        })
        .set_buttons(rfd::MessageButtons::OkCancel)
        .show()
        == rfd::MessageDialogResult::Ok
    {
        package.stage(&root()?)?.launch(lang, None)?;
        #[cfg(windows)]
        let _ = shell::win::defaults();
        #[cfg(target_os = "linux")]
        if rfd::MessageDialog::new()
            .set_title(format!("SpaceLibre ZIP · {}", lang.shell_labels()[0]))
            .set_description(format!(
                "{}\n\nZIP · 7Z · RAR · ISO · GLB · DOCX · XLSX · APK · DEB · RPM …",
                lang.shell_labels()[3]
            ))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            == rfd::MessageDialogResult::Yes
        {
            shell::mime::set_defaults()?;
        }
    }
    Ok(true)
}

fn main() {
    #[derive(serde::Deserialize)]
    struct Preferences {
        lang: Lang,
    }
    let language = dirs::config_dir()
        .and_then(|p| fs::read(p.join("spacelibre-zip/settings.json")).ok())
        .and_then(|bytes| serde_json::from_slice::<Preferences>(&bytes).ok())
        .map(|p| p.lang)
        .unwrap_or_default();
    if let Err(error) = install(language) {
        rfd::MessageDialog::new()
            .set_title("SpaceLibre ZIP")
            .set_description(format!("{}\n{error}", language.t(Key::InstallFailed)))
            .set_level(rfd::MessageLevel::Error)
            .show();
        std::process::exit(1);
    }
}
