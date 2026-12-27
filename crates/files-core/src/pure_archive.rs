//! Pure-Rust archive inspection & extraction helpers for TAR (USTAR),
//! ISO 9660 images, and RAR4/RAR5 magic header detection.

use std::fs;
use std::path::{Component, Path};

/// Detected archive format from header bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PureArchiveFormat {
    Tar,
    Iso9660,
    Rar4,
    Rar5,
    Unknown,
}

/// Entry metadata returned by pure-Rust TAR / ISO readers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PureArchiveEntry {
    pub path: String,
    pub size: u64,
    pub is_dir: bool,
    pub offset: u64,
}

const RAR4_MAGIC: &[u8] = b"Rar!\x1A\x07\x00";
const RAR5_MAGIC: &[u8] = b"Rar!\x1A\x07\x01\x00";
const ISO_PVD_OFFSET: usize = 0x8000;
const ISO_SECTOR_SIZE: usize = 2048;

/// Sniff RAR4 / RAR5 signature bytes.
pub fn inspect_rar_magic(header: &[u8]) -> Option<&'static str> {
    if header.starts_with(RAR5_MAGIC) {
        Some("RAR5")
    } else if header.starts_with(RAR4_MAGIC) {
        Some("RAR4")
    } else {
        None
    }
}

/// Detect archive format purely from in-memory header bytes.
pub fn detect_archive_format(header: &[u8]) -> PureArchiveFormat {
    if header.starts_with(RAR5_MAGIC) {
        return PureArchiveFormat::Rar5;
    }
    if header.starts_with(RAR4_MAGIC) {
        return PureArchiveFormat::Rar4;
    }
    if header.len() >= ISO_PVD_OFFSET + 6 && &header[ISO_PVD_OFFSET + 1..ISO_PVD_OFFSET + 6] == b"CD001" {
        return PureArchiveFormat::Iso9660;
    }
    if header.len() >= 262 && &header[257..262] == b"ustar" {
        return PureArchiveFormat::Tar;
    }
    PureArchiveFormat::Unknown
}

fn parse_octal_field(field: &[u8]) -> Result<u64, String> {
    let trimmed = field
        .iter()
        .copied()
        .take_while(|&b| b != 0)
        .collect::<Vec<_>>();
    let s = std::str::from_utf8(&trimmed)
        .map_err(|_| "Invalid UTF-8 in TAR octal field".to_string())?
        .trim();
    if s.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(s, 8).map_err(|e| format!("Invalid TAR octal value \"{s}\": {e}"))
}

fn cstr_field(field: &[u8]) -> String {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end]).trim().to_string()
}

fn is_safe_relative_path(raw: &str) -> bool {
    if raw.is_empty() || raw.starts_with('/') || raw.starts_with('\\') {
        return false;
    }
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' {
        return false;
    }
    for comp in Path::new(raw).components() {
        if matches!(
            comp,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        ) {
            return false;
        }
    }
    true
}

/// Parse entries from a pure-Rust USTAR `.tar` byte slice.
pub fn list_tar_entries(data: &[u8]) -> Result<Vec<PureArchiveEntry>, String> {
    let mut entries = Vec::new();
    let mut pos = 0usize;
    while pos + 512 <= data.len() {
        let hdr = &data[pos..pos + 512];
        if hdr.iter().all(|&b| b == 0) {
            break;
        }
        let name = cstr_field(&hdr[0..100]);
        let prefix = cstr_field(&hdr[345..500]);
        let full_path = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let size = parse_octal_field(&hdr[124..136])?;
        let typeflag = hdr[156];
        let is_dir = typeflag == b'5' || full_path.ends_with('/');
        let data_offset = pos + 512;
        if !full_path.is_empty() {
            entries.push(PureArchiveEntry {
                path: full_path,
                size,
                is_dir,
                offset: data_offset as u64,
            });
        }
        let padded = ((size as usize) + 511) & !511;
        pos = data_offset
            .checked_add(padded)
            .ok_or_else(|| "TAR archive offset overflow".to_string())?;
    }
    Ok(entries)
}

/// Extract a USTAR `.tar` byte slice to `dest`, rejecting path traversal attempts.
pub fn extract_tar_to_dir(data: &[u8], dest: &Path) -> Result<usize, String> {
    let entries = list_tar_entries(data)?;
    fs::create_dir_all(dest).map_err(|e| format!("Failed to create destination: {e}"))?;
    let mut extracted = 0usize;
    for entry in entries {
        if !is_safe_relative_path(&entry.path) {
            return Err(format!("Unsafe archive entry path rejected: {}", entry.path));
        }
        let target = dest.join(&entry.path);
        if entry.is_dir {
            fs::create_dir_all(&target)
                .map_err(|e| format!("Failed to create dir {}: {e}", target.display()))?;
        } else {
            let start = entry.offset as usize;
            let end = start
                .checked_add(entry.size as usize)
                .ok_or_else(|| "TAR entry size overflow".to_string())?;
            if end > data.len() {
                return Err(format!("Truncated TAR entry: {}", entry.path));
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create parent dir: {e}"))?;
            }
            fs::write(&target, &data[start..end])
                .map_err(|e| format!("Failed to write {}: {e}", target.display()))?;
            extracted += 1;
        }
    }
    Ok(extracted)
}

fn read_u32_le(slice: &[u8]) -> u32 {
    u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]])
}

fn strip_iso_version(name: &str) -> String {
    name.split(';').next().unwrap_or(name).to_string()
}

fn walk_iso_dir(
    data: &[u8],
    lba: u32,
    size: u32,
    prefix: &str,
    out: &mut Vec<PureArchiveEntry>,
    depth: usize,
) -> Result<(), String> {
    if depth > 16 {
        return Ok(());
    }
    let dir_start = (lba as usize)
        .checked_mul(ISO_SECTOR_SIZE)
        .ok_or_else(|| "ISO directory LBA overflow".to_string())?;
    let dir_end = dir_start
        .checked_add(size as usize)
        .ok_or_else(|| "ISO directory size overflow".to_string())?;
    if dir_end > data.len() {
        return Err("Truncated ISO 9660 directory extent".to_string());
    }

    let mut pos = dir_start;
    while pos < dir_end {
        let len = data[pos] as usize;
        if len == 0 {
            let next_sector = ((pos - dir_start) / ISO_SECTOR_SIZE + 1) * ISO_SECTOR_SIZE;
            pos = dir_start + next_sector;
            continue;
        }
        if pos + len > dir_end || len < 34 {
            break;
        }
        let rec = &data[pos..pos + len];
        let ext_lba = read_u32_le(&rec[2..6]);
        let ext_size = read_u32_le(&rec[10..14]);
        let flags = rec[25];
        let is_dir = (flags & 0x02) != 0;
        let id_len = rec[32] as usize;
        if 33 + id_len > len {
            break;
        }
        let id_bytes = &rec[33..33 + id_len];
        if id_bytes != [0] && id_bytes != [1] {
            let raw_name = String::from_utf8_lossy(id_bytes);
            let clean_name = strip_iso_version(&raw_name);
            let full_path = if prefix.is_empty() {
                clean_name
            } else {
                format!("{prefix}/{clean_name}")
            };
            out.push(PureArchiveEntry {
                path: full_path.clone(),
                size: ext_size as u64,
                is_dir,
                offset: (ext_lba as u64) * (ISO_SECTOR_SIZE as u64),
            });
            if is_dir {
                walk_iso_dir(data, ext_lba, ext_size, &full_path, out, depth + 1)?;
            }
        }
        pos += len;
    }
    Ok(())
}

/// Recursively list entries inside a pure-Rust ISO 9660 image byte slice.
pub fn list_iso_entries(data: &[u8]) -> Result<Vec<PureArchiveEntry>, String> {
    if data.len() < ISO_PVD_OFFSET + ISO_SECTOR_SIZE {
        return Err("Data too small to be an ISO 9660 image".to_string());
    }
    let pvd = &data[ISO_PVD_OFFSET..ISO_PVD_OFFSET + ISO_SECTOR_SIZE];
    if pvd[0] != 1 || &pvd[1..6] != b"CD001" {
        return Err("Invalid ISO 9660 Primary Volume Descriptor".to_string());
    }
    let root_rec = &pvd[156..190];
    let root_lba = read_u32_le(&root_rec[2..6]);
    let root_size = read_u32_le(&root_rec[10..14]);
    let mut entries = Vec::new();
    walk_iso_dir(data, root_lba, root_size, "", &mut entries, 0)?;
    Ok(entries)
}

/// Extract a single file entry from an ISO 9660 image byte slice.
pub fn extract_iso_entry(data: &[u8], entry: &PureArchiveEntry) -> Result<Vec<u8>, String> {
    if entry.is_dir {
        return Err("Cannot extract directory entry bytes".to_string());
    }
    let start = entry.offset as usize;
    let end = start
        .checked_add(entry.size as usize)
        .ok_or_else(|| "ISO entry size overflow".to_string())?;
    if end > data.len() {
        return Err(format!("Truncated ISO entry: {}", entry.path));
    }
    Ok(data[start..end].to_vec())
}

fn walk_iso_dir_file<R: std::io::Read + std::io::Seek>(
    reader: &mut R,
    file_len: u64,
    lba: u32,
    size: u32,
    prefix: &str,
    out: &mut Vec<PureArchiveEntry>,
    depth: usize,
) -> Result<(), String> {
    if depth > 32 {
        return Err("ISO directory nesting limit exceeded".to_string());
    }
    let start = (lba as u64).saturating_mul(ISO_SECTOR_SIZE as u64);
    let max_dir_bytes = (size as u64).min(16 * 1024 * 1024);
    if start >= file_len || start.saturating_add(max_dir_bytes) > file_len {
        return Ok(());
    }
    reader
        .seek(std::io::SeekFrom::Start(start))
        .map_err(|e| format!("ISO seek failed: {e}"))?;
    let mut dir_buf = vec![0u8; max_dir_bytes as usize];
    reader
        .read_exact(&mut dir_buf)
        .map_err(|e| format!("ISO dir read failed: {e}"))?;

    let mut pos = 0usize;
    while pos < dir_buf.len() {
        let len = dir_buf[pos] as usize;
        if len == 0 {
            let next_sector = ((pos / ISO_SECTOR_SIZE) + 1) * ISO_SECTOR_SIZE;
            if next_sector >= dir_buf.len() {
                break;
            }
            pos = next_sector;
            continue;
        }
        if len < 34 || pos + len > dir_buf.len() {
            break;
        }
        let rec = &dir_buf[pos..pos + len];
        let ext_lba = read_u32_le(&rec[2..6]);
        let ext_size = read_u32_le(&rec[10..14]);
        let flags = rec[25];
        let is_dir = (flags & 0x02) != 0;
        let id_len = rec[32] as usize;
        if 33 + id_len > len {
            break;
        }
        let id_bytes = &rec[33..33 + id_len];
        if id_bytes != [0] && id_bytes != [1] {
            let raw_name = String::from_utf8_lossy(id_bytes);
            let clean_name = strip_iso_version(&raw_name);
            let full_path = if prefix.is_empty() {
                clean_name
            } else {
                format!("{prefix}/{clean_name}")
            };
            out.push(PureArchiveEntry {
                path: full_path.clone(),
                size: ext_size as u64,
                is_dir,
                offset: (ext_lba as u64) * (ISO_SECTOR_SIZE as u64),
            });
            if is_dir {
                walk_iso_dir_file(reader, file_len, ext_lba, ext_size, &full_path, out, depth + 1)?;
            }
        }
        pos += len;
    }
    Ok(())
}

/// Stream-list entries inside an ISO 9660 image file using `File::seek` (O(1) memory even for multi-GB ISOs).
pub fn list_iso_entries_from_file(path: &Path) -> Result<Vec<PureArchiveEntry>, String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).map_err(|e| format!("Failed to open ISO: {e}"))?;
    let file_len = f
        .metadata()
        .map_err(|e| format!("Failed to stat ISO: {e}"))?
        .len();
    if file_len < (ISO_PVD_OFFSET + ISO_SECTOR_SIZE) as u64 {
        return Err("File too small to be an ISO 9660 image".to_string());
    }
    f.seek(SeekFrom::Start(ISO_PVD_OFFSET as u64))
        .map_err(|e| format!("ISO seek failed: {e}"))?;
    let mut pvd = [0u8; ISO_SECTOR_SIZE];
    f.read_exact(&mut pvd)
        .map_err(|e| format!("Failed to read ISO PVD: {e}"))?;
    if pvd[0] != 1 || &pvd[1..6] != b"CD001" {
        return Err("Invalid ISO 9660 Primary Volume Descriptor".to_string());
    }
    let root_rec = &pvd[156..190];
    let root_lba = read_u32_le(&root_rec[2..6]);
    let root_size = read_u32_le(&root_rec[10..14]);
    let mut entries = Vec::new();
    walk_iso_dir_file(&mut f, file_len, root_lba, root_size, "", &mut entries, 0)?;
    Ok(entries)
}

/// Stream-extract a single entry from an ISO 9660 image file using `File::seek`.
pub fn extract_iso_entry_from_file(
    path: &Path,
    entry: &PureArchiveEntry,
) -> Result<Vec<u8>, String> {
    use std::io::{Read, Seek, SeekFrom};
    if entry.is_dir {
        return Err("Cannot extract directory entry bytes".to_string());
    }
    let mut f = std::fs::File::open(path).map_err(|e| format!("Failed to open ISO: {e}"))?;
    let file_len = f
        .metadata()
        .map_err(|e| format!("Failed to stat ISO: {e}"))?
        .len();
    let end = entry
        .offset
        .checked_add(entry.size)
        .ok_or_else(|| "ISO entry size overflow".to_string())?;
    if end > file_len {
        return Err(format!("Truncated ISO entry: {}", entry.path));
    }
    f.seek(SeekFrom::Start(entry.offset))
        .map_err(|e| format!("ISO seek failed: {e}"))?;
    let mut out = vec![0u8; entry.size as usize];
    f.read_exact(&mut out)
        .map_err(|e| format!("ISO entry read failed: {e}"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_tar_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        for (name, body) in entries {
            let mut hdr = [0u8; 512];
            let name_bytes = name.as_bytes();
            hdr[..name_bytes.len()].copy_from_slice(name_bytes);
            let size_str = format!("{:011o}\0", body.len());
            hdr[124..136].copy_from_slice(size_str.as_bytes());
            hdr[156] = b'0';
            hdr[257..262].copy_from_slice(b"ustar");
            out.extend_from_slice(&hdr);
            out.extend_from_slice(body);
            let rem = body.len() % 512;
            if rem != 0 {
                out.extend(std::iter::repeat_n(0u8, 512 - rem));
            }
        }
        out.extend(std::iter::repeat_n(0u8, 1024));
        out
    }

    fn build_synthetic_iso(file_name: &str, content: &[u8]) -> Vec<u8> {
        let mut img = vec![0u8; 20 * ISO_SECTOR_SIZE];
        // PVD at sector 16
        let pvd = &mut img[ISO_PVD_OFFSET..ISO_PVD_OFFSET + ISO_SECTOR_SIZE];
        pvd[0] = 1;
        pvd[1..6].copy_from_slice(b"CD001");
        // Root directory record at PVD[156..190], pointing to sector 18
        pvd[156] = 34;
        pvd[158..162].copy_from_slice(&18u32.to_le_bytes());
        pvd[166..170].copy_from_slice(&(ISO_SECTOR_SIZE as u32).to_le_bytes());
        pvd[181] = 0x02;
        pvd[188] = 1;
        pvd[189] = 0;

        // Root directory sector 18
        let dir = &mut img[18 * ISO_SECTOR_SIZE..19 * ISO_SECTOR_SIZE];
        let id = file_name.as_bytes();
        let rec_len = 33 + id.len() + if id.len().is_multiple_of(2) { 1 } else { 0 };
        dir[0] = rec_len as u8;
        dir[2..6].copy_from_slice(&19u32.to_le_bytes());
        dir[10..14].copy_from_slice(&(content.len() as u32).to_le_bytes());
        dir[25] = 0x00;
        dir[32] = id.len() as u8;
        dir[33..33 + id.len()].copy_from_slice(id);

        // File data sector 19
        img[19 * ISO_SECTOR_SIZE..19 * ISO_SECTOR_SIZE + content.len()].copy_from_slice(content);
        img
    }

    #[test]
    fn test_rar_magic_detection() {
        assert_eq!(inspect_rar_magic(b"Rar!\x1A\x07\x00xx"), Some("RAR4"));
        assert_eq!(inspect_rar_magic(b"Rar!\x1A\x07\x01\x00xx"), Some("RAR5"));
        assert_eq!(inspect_rar_magic(b"PK\x03\x04"), None);
    }

    #[test]
    fn test_tar_list_extract_and_traversal_block() {
        let tar = build_tar_bytes(&[("hello/world.txt", b"hello tar")]);
        assert_eq!(detect_archive_format(&tar), PureArchiveFormat::Tar);
        let entries = list_tar_entries(&tar).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path, "hello/world.txt");

        let dest = std::env::temp_dir().join(format!("files_core_tar_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dest);
        let count = extract_tar_to_dir(&tar, &dest).unwrap();
        assert_eq!(count, 1);
        assert_eq!(fs::read(dest.join("hello/world.txt")).unwrap(), b"hello tar");
        let _ = fs::remove_dir_all(&dest);

        let evil = build_tar_bytes(&[("../escape.txt", b"nope")]);
        assert!(extract_tar_to_dir(&evil, &dest).is_err());
    }

    #[test]
    fn test_iso_list_and_extract() {
        let iso = build_synthetic_iso("README.TXT;1", b"ISO content!");
        assert_eq!(detect_archive_format(&iso), PureArchiveFormat::Iso9660);
        let entries = list_iso_entries(&iso).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path, "README.TXT");
        let data = extract_iso_entry(&iso, &entries[0]).unwrap();
        assert_eq!(data, b"ISO content!");
    }
}
