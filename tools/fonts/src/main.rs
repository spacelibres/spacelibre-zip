//! Rebuild from the repository root after editing translations.
use read_fonts::{FontRef, collections::IntSet};
use skera::{DEFAULT_LAYOUT_FEATURES, Plan, SubsetFlags, subset_font};
use std::{fs, path::Path};
fn main() {
    let mut chars = IntSet::<u32>::empty();
    for file in [
        "src/i18n.rs",
        "src/main.rs",
        "src/ui.rs",
        "src/dialogs.rs",
        "src/browser.rs",
        "src/usb/messages.txt",
    ]
    .map(Into::into)
    .into_iter()
    .chain(
        fs::read_dir("src/locales")
            .unwrap()
            .map(|entry| entry.unwrap().path()),
    ) {
        chars.extend(fs::read_to_string(file).unwrap().chars().map(u32::from));
    }
    let root = Path::new("assets/fonts");
    let bytes = fs::read(root.join("NotoSansCJKsc-Regular.otf")).unwrap();
    let font = FontRef::new(&bytes).unwrap();
    let plan = Plan::new(
        &IntSet::empty(),
        &chars,
        &font,
        SubsetFlags::SUBSET_FLAGS_NO_HINTING,
        &IntSet::empty(),
        &IntSet::all(),
        &DEFAULT_LAYOUT_FEATURES.iter().copied().collect(),
        &IntSet::all(),
        &IntSet::all(),
    );
    let out = subset_font(&font, &plan).unwrap();
    FontRef::new(&out).unwrap();
    println!("CJK {} -> {} bytes", bytes.len(), out.len());
    fs::write(root.join("CJK-UI.otf"), out).unwrap();
}
