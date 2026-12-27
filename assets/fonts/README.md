# Bundled Noto fonts

The desktop binary embeds unmodified fonts for offline use. The fonts retain their original copyrights and are distributed under the SIL Open Font License 1.1.

- [Noto Sans, Arabic, Bengali, Devanagari, Hebrew and Thai](https://github.com/notofonts/noto-fonts/tree/main/hinted/ttf) use the Regular TTF files and [OFL.txt](OFL.txt).
- [Noto Sans CJK SC Regular](https://github.com/notofonts/noto-cjk/tree/main/Sans/OTF/SimplifiedChinese) uses [CJK-OFL.txt](CJK-OFL.txt).

The desktop translation tests check the full catalog using the bundled fonts and egui's defaults without reading the host font directory. Run `cargo test --release --locked --bin spacelibre-zip` after adding a language.
