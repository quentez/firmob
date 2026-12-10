//! FOT format primitives. No firmware or extracted application code is included.

use std::collections::HashSet;

const fn step(mut key: u32) -> u32 {
    let mut i = 0;
    while i < 8 {
        key = (key >> 1) ^ if key & 1 != 0 { 0xA300_0000 } else { 0 };
        i += 1;
    }
    key
}

const TABLE: [u32; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        table[i] = step(i as u32);
        i += 1;
    }
    table
};

/// XOR scrambler; its own inverse.
pub fn crypt(data: &[u8], mut key: u32) -> Vec<u8> {
    data.iter()
        .map(|byte| {
            let low = key as u8;
            key = (key >> 8) ^ TABLE[low as usize];
            byte ^ low
        })
        .collect()
}

/// CRC-CCITT, as Python's binascii.crc_hqx.
pub fn crc16(data: &[u8], seed: u16) -> u16 {
    data.iter().fold(seed, |mut crc, &byte| {
        crc ^= (byte as u16) << 8;
        for _ in 0..8 {
            crc = (crc << 1) ^ if crc & 0x8000 != 0 { 0x1021 } else { 0 };
        }
        crc
    })
}

pub fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(u32::MAX, |mut crc, &byte| {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = (crc >> 1) ^ if crc & 1 != 0 { 0xEDB8_8320 } else { 0 };
        }
        crc
    })
}

pub fn u16_at(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([data[offset], data[offset + 1]])
}

pub fn u32_at(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([data[offset], data[offset + 1], data[offset + 2], data[offset + 3]])
}

pub fn put_u16(data: &mut [u8], offset: usize, value: u16) {
    data[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

pub fn ensure(condition: bool, message: impl Into<String>) -> Result<(), String> {
    if condition { Ok(()) } else { Err(message.into()) }
}

#[derive(Clone, Debug)]
pub struct Section {
    pub name: &'static str,
    pub offset: usize,
    pub header_size: usize,
    pub size: usize,
    pub blocks: usize,
}

pub fn section(data: &[u8], offset: usize, name: &'static str) -> Result<Section, String> {
    ensure(offset + 16 <= data.len(), format!("{name}: header out of bounds"))?;
    let magic: Vec<u8> = name.bytes().map(|c| c | 0x80).collect();
    ensure(data[offset..offset + 4] == magic[..], format!("{name}: unexpected section magic"))?;
    let header_size = u32_at(data, offset + 4) as usize;
    let size = u32_at(data, offset + 8) as usize;
    ensure(
        crc16(&data[offset..offset + 14], 0xFFFF) == u16_at(data, offset + 14),
        format!("{name}: section header CRC mismatch"),
    )?;
    ensure(
        size != 0 && u16_at(data, offset + 12) == 0x10,
        format!("{name}: unsupported empty section or encryption flags"),
    )?;
    let blocks = size.div_ceil(512);
    ensure(
        header_size >= 16 + blocks * 2 && offset + header_size + blocks * 512 <= data.len(),
        format!("{name}: invalid header size or payload bounds"),
    )?;
    Ok(Section { name, offset, header_size, size, blocks })
}

pub fn decode_section(data: &[u8], sec: &Section, key: u32) -> Result<Vec<u8>, String> {
    let mut decoded = Vec::with_capacity(sec.blocks * 512);
    for block in 0..sec.blocks {
        let checksum = u16_at(data, sec.offset + 16 + block * 2);
        let start = sec.offset + sec.header_size + block * 512;
        let plain = crypt(&data[start..start + 512], key ^ checksum as u32);
        ensure(
            crc16(&plain, (block + 1) as u16) == checksum,
            format!("{}: block {block} CRC mismatch", sec.name),
        )?;
        decoded.extend(plain);
    }
    decoded.truncate(sec.size);
    Ok(decoded)
}

/// Checks the resource directory: its bounds, and that its names are safe and unique.
pub fn check_resources(data: &[u8]) -> Result<(), String> {
    ensure(
        data.len() >= 32 && data[..4] == [0xC5, 0xCE, 0xD4, 0xD2],
        "Missing resource ENTR directory",
    )?;
    let end = 32 + u32_at(data, 28) as usize * 32;
    ensure(end <= data.len(), "Resource directory out of bounds")?;
    let mut names = HashSet::new();
    for entry in data[32..end].chunks(32) {
        let name = entry[..24].split(|&b| b == 0).next().unwrap_or_default();
        ensure(
            name.is_ascii() && !matches!(name, b"" | b"." | b"..")
                && !name.contains(&b'/') && !name.contains(&b'\\') && names.insert(name),
            format!("Unsafe or duplicate resource name: {:?}", String::from_utf8_lossy(name)),
        )?;
        let size = u32_at(entry, 28) as usize;
        let start = (u32_at(entry, 24) as usize).checked_sub(0x1100_0000);
        ensure(
            start.is_some_and(|start| start >= end && start + size <= data.len()),
            format!("Resource out of bounds: {}", String::from_utf8_lossy(name)),
        )?;
    }
    Ok(())
}
