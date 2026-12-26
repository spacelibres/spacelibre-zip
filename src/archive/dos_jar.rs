//! JAR32 1.02 (.j). Solid packet framing is separate from the record CRCs.
use super::{
    extended::{Mode, other},
    *,
};
use std::io::{Seek, SeekFrom};
use unarc_rs::jar::JarArchive;

const LIMIT: u64 = 256 << 20;

// Validate the role of every packet, including continuations. Flipping the
// metadata bit leaves both the compressed payload and its record CRCs intact.
fn stream(
    reader: &mut BufReader<File>,
    mut pos: u64,
    end: u64,
    metadata: bool,
    p: &Progress,
) -> Result<u64> {
    let mut signature = [0; 6];
    if pos + 6 > end {
        return Err(Error::Changed);
    }
    reader.read_exact(&mut signature)?;
    if signature != [0x19, 0x96, 0x05, 0x30, 0x16, 0x30] {
        return Err(Error::Changed);
    }
    pos += 6;
    let mut first = true;
    loop {
        p.check()?;
        if pos + 3 > end {
            return Err(Error::Changed);
        }
        let mut header = [0; 3];
        reader.read_exact(&mut header)?;
        let [lo, hi, flags] = header;
        let length = u16::from_le_bytes([lo, hi]);
        pos += 3 + u64::from(length);
        let expected = u8::from(first) | (u8::from(metadata) << 2);
        if flags & !2 != expected || length == 0 || pos > end {
            return Err(Error::Changed);
        }
        reader.seek_relative(i64::from(length))?;
        if flags & 2 != 0 {
            return Ok(pos);
        }
        first = false;
    }
}

pub(super) fn visit(file: File, p: &Progress, mode: &mut Mode<'_>) -> Result<()> {
    p.check()?;
    let size = file.metadata()?.len();
    if size > LIMIT {
        return Err(Error::Limit);
    }
    let mut reader = BufReader::new(file);
    let mut header = [0; 64];
    reader.read_exact(&mut header)?;
    let header = unarc_rs::jar::jar_archive::JarHeader::load_from(&header).map_err(other)?;
    let mut pos = u64::from(header.data_offset);
    // The historical field name is misleading. This is a relative offset.
    let directory = pos + u64::from(header.uncompressed_size);
    if pos + u64::from(header.compressed_size) != size || directory + 4 >= size {
        return Err(Error::Changed);
    }
    reader.seek(SeekFrom::Start(pos))?;
    while pos < directory {
        pos = stream(&mut reader, pos, directory, false, p)?;
    }
    if stream(&mut reader, directory, size - 4, true, p)? != size - 4 {
        return Err(Error::Changed);
    }

    reader.rewind()?;
    let mut archive = JarArchive::new(reader).map_err(other)?;
    archive.set_output_limit(LIMIT as usize);
    while let Some(item) = archive.get_next_entry().map_err(other)? {
        p.check()?;
        let entry = Entry {
            name: portable(&item.name)?,
            dir: item.is_directory,
            size: u64::from(item.original_size),
            packed: None,
            encrypted: false,
        };
        if !entry.dir && mode.wants(&entry.name)? {
            let bytes = archive.read_entry(&item).map_err(other)?;
            mode.entry(entry, &mut bytes.as_slice())?;
        } else {
            mode.entry(entry, &mut io::empty())?;
        }
    }
    Ok(())
}
