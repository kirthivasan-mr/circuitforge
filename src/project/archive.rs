//! Small, uncompressed ZIP32 writer for the flat KiCad output set. Reject
//! oversized entries and unsafe paths. The caller publishes only a complete ZIP.
use super::*;
use std::collections::BTreeMap;

pub(crate) fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & (0u32.wrapping_sub(crc & 1)));
        }
    }
    !crc
}

pub(super) fn zip(files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    let mut directory = Vec::new();
    let count = u16::try_from(files.len())?;
    for (name, data) in files {
        ensure!(
            !name.is_empty()
                && !name.contains(['/', '\\', ':', '\0'])
                && name != "."
                && name != "..",
            "unsafe ZIP name"
        );
        let offset = u32::try_from(body.len())?;
        let size = u32::try_from(data.len())?;
        let length = u16::try_from(name.len())?;
        let checksum = crc32(data);
        body.extend_from_slice(b"PK\x03\x04");
        directory.extend_from_slice(b"PK\x01\x02\x14\x00");
        for record in [&mut body, &mut directory] {
            // v2.0, UTF-8, stored, midnight 1980-01-01.
            for field in [20u16, 0x800, 0, 0, 33] {
                record.extend(field.to_le_bytes());
            }
            for field in [checksum, size, size] {
                record.extend(field.to_le_bytes());
            }
            record.extend(length.to_le_bytes());
            record.extend([0; 2]);
        }
        body.extend(name.as_bytes());
        body.extend(data);
        directory.extend([0; 10]); // comment, disk, attributes
        directory.extend(offset.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let offset = u32::try_from(body.len())?;
    let size = u32::try_from(directory.len())?;
    ensure!(offset.checked_add(size).is_some(), "ZIP32 size limit");
    body.extend(directory);
    body.extend_from_slice(b"PK\x05\x06\0\0\0\0");
    body.extend(count.to_le_bytes());
    body.extend(count.to_le_bytes());
    body.extend(size.to_le_bytes());
    body.extend(offset.to_le_bytes());
    body.extend([0; 2]);
    Ok(body)
}
