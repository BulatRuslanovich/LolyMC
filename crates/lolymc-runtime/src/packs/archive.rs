//! Read only ordinary ZIP entries. Extraction uses a separate, validated destination,
//! never a path returned directly by the ZIP reader.
use crate::{Result, downloads::is_link, launch::Cancel};
use lolymc_core::{
    install::Checksum,
    packs::{MAX_ENTRIES, MAX_INDEX, MAX_TOTAL, Paths},
};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::Path,
};
use zip::ZipArchive;

pub(super) type Archive = ZipArchive<BufReader<File>>;
fn bad_message() -> &'static str {
    tr!(archive_invalid_zip_directory_or_archive)
}
const MAX_DIRECTORY: u64 = 64 * 1024 * 1024;

// zip 6 builds an index keyed by filename and silently folds duplicate entries.
// Limit the declared directory before allocation and compare its record count
// against the resulting unique names. Standard ZIP and ZIP64 are both accepted.
fn directory(file: &mut File) -> Result<(usize, u64)> {
    let len = file.metadata()?.len();
    if !(22..=MAX_TOTAL + MAX_DIRECTORY).contains(&len) {
        return Err(bad_message().into());
    }
    let mut tail = vec![0; len.min(65_535 + 22 + 20) as usize];
    file.seek(SeekFrom::End(-(tail.len() as i64)))?;
    file.read_exact(&mut tail)?;
    let end = tail
        .windows(22)
        .rposition(|b| b.starts_with(b"PK\x05\x06"))
        .ok_or(bad_message())?;
    let header = &tail[end..];
    let word = |pos| u16::from_le_bytes([header[pos], header[pos + 1]]);
    if header.len() != 22 + usize::from(word(20))
        || word(4) != 0
        || word(6) != 0
        || word(8) != word(10)
    {
        return Err(bad_message().into());
    }
    let mut count = u64::from(word(10));
    let mut size = u64::from(u32::from_le_bytes(header[12..16].try_into()?));
    let mut offset = u64::from(u32::from_le_bytes(header[16..20].try_into()?));
    let mut catalog_end = len - header.len() as u64;
    if end >= 20 && tail[end - 20..end - 16] == *b"PK\x06\x07" {
        let start = u64::from_le_bytes(tail[end - 12..end - 4].try_into()?);
        if start > catalog_end.saturating_sub(76) {
            return Err(bad_message().into());
        }
        file.seek(SeekFrom::Start(start))?;
        let mut record = [0; 56];
        file.read_exact(&mut record)?;
        if !record.starts_with(b"PK\x06\x06")
            || record[16..24] != [0; 8]
            || record[24..32] != record[32..40]
        {
            return Err(bad_message().into());
        }
        count = u64::from_le_bytes(record[32..40].try_into()?);
        size = u64::from_le_bytes(record[40..48].try_into()?);
        offset = u64::from_le_bytes(record[48..56].try_into()?);
        catalog_end = start;
    }
    if count == 0
        || count > MAX_ENTRIES as u64
        || size > MAX_DIRECTORY
        || offset.checked_add(size) != Some(catalog_end)
    {
        return Err(bad_message().into());
    }
    file.rewind()?;
    Ok((count as usize, offset))
}

pub(super) fn open(path: &Path, cancel: &Cancel) -> Result<Archive> {
    cancel.check()?;
    let meta = path.symlink_metadata()?;
    if is_link(&meta) || !meta.is_file() {
        return Err(tr!(archive_choose_a_regular_archive_file).into());
    }
    let mut file = File::open(path)?;
    let (count, offset) = directory(&mut file)?;
    let mut zip = ZipArchive::new(BufReader::new(file))?;
    if zip.len() != count || zip.central_directory_start() != offset || zip.offset() != 0 {
        return Err(tr!(archive_duplicate_names_or_invalid_zip).into());
    }
    // Check both copies of each name and the byte ranges before using any entry.
    zip.validate_header_consistency()?;
    cancel.check()?;
    let mut paths = Paths::default();
    let mut ranges = Vec::with_capacity(count);
    for n in 0..count {
        cancel.check()?;
        let item = zip.by_index_raw(n)?;
        let name = item.name()?;
        let dir = item.is_dir();
        let mode = item.unix_mode().unwrap_or_default() & 0o170000;
        if item.encrypted()
            || item.is_symlink()
            || (mode != 0 && mode != if dir { 0o040000 } else { 0o100000 })
            || (dir && item.size() != 0)
            || name.contains('\u{fffd}')
        {
            return Err(tr!(archive_the_archive_contains_an_invalid).into());
        }
        paths.add(name.strip_suffix('/').unwrap_or(&name), dir, item.size())?;
        let start = item.data_start().ok_or(bad_message())?;
        let stop = start
            .checked_add(item.compressed_size())
            .ok_or(bad_message())?;
        if stop > offset || item.header_start() >= start {
            return Err(bad_message().into());
        }
        ranges.push((item.header_start(), stop));
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|p| p[0].1 > p[1].0) {
        return Err(tr!(archive_overlapping_zip_entries).into());
    }
    Ok(zip)
}

pub(super) fn index(zip: &mut Archive, name: &str) -> Result<Vec<u8>> {
    let item = zip.by_name(name)?;
    let size = item.size();
    if !item.is_file() || size > MAX_INDEX {
        return Err(tr!(archive_invalid_instance_metadata_size).into());
    }
    let mut bytes = Vec::new();
    item.take(size + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != size {
        return Err(bad_message().into());
    }
    Ok(bytes)
}

/// Hash the actual file handle used to read the index or payloads. A file
/// replacing the archive path during inspection must not acquire its approval.
pub(super) fn digest(zip: Archive, cancel: &Cancel) -> Result<Checksum> {
    let mut reader = zip.into_inner();
    reader.rewind()?;
    let mut digest = Sha256::new();
    let mut buffer = vec![0; 128 * 1024];
    let mut remaining = MAX_TOTAL + MAX_DIRECTORY;
    loop {
        cancel.check()?;
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            return Ok(Checksum::Sha256(format!("{:x}", digest.finalize())));
        }
        remaining = remaining.checked_sub(n as u64).ok_or(bad_message())?;
        digest.update(&buffer[..n]);
    }
}
