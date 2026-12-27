//! Print the exact set of input/output profiles of this build as TSV.
use spacelibre_zip::archive::{FORMATS, Kind};
fn main() {
    println!("format\tsuffix\tprofile\tlist\ttest\textract\tcreate\tsplit");
    for format in FORMATS {
        let kind = match (format.kind, format.codec) {
            (Kind::Cpio | Kind::Tar, Some(_)) => "combination",
            (Kind::Stream | Kind::Ice | Kind::PackIce, _) => "stream",
            (
                Kind::Uue
                | Kind::Xxe
                | Kind::MacBinary
                | Kind::BinHex
                | Kind::AppleSingle
                | Kind::AppleDouble,
                _,
            ) => "encoding",
            (
                Kind::Wim
                | Kind::T64
                | Kind::D64
                | Kind::Adf
                | Kind::Dms
                | Kind::Hdf
                | Kind::Atr
                | Kind::Fat
                | Kind::Msa
                | Kind::Imd
                | Kind::D88
                | Kind::Td0
                | Kind::Cqm
                | Kind::Edsk
                | Kind::Esd
                | Kind::Swm
                | Kind::Squash
                | Kind::Cram
                | Kind::Iso
                | Kind::Udf,
                _,
            ) => "image",
            (Kind::Sq | Kind::DosJar, _) => "legacy",
            (Kind::Rpm, _) => "package",
            _ => "archive",
        };
        let (create, split) = if format.writable() {
            (
                "yes",
                match format.kind {
                    Kind::Zip => "001,z01,ZIP64",
                    Kind::Pna => "001,partN.pna",
                    Kind::Swm => "swm",
                    Kind::Rar => "partNN.rar",
                    _ => "001",
                },
            )
        } else {
            ("no", "-")
        };
        println!(
            "{}\t{}\t{kind}\tyes\tyes\tyes\t{create}\t{split}",
            format.label, format.suffix
        );
    }
}
