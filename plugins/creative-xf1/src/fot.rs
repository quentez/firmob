//! Validates, patches and rebuilds the reviewed FOT layouts, entirely in memory.

use crate::catalog::{RELEASES, Release};
use crate::feedback;
use crate::format::*;
use sha2::{Digest, Sha256};

const CODE_KEY: u32 = 0xBA3E_1ABE;
const LVMG: u32 = 0x474D_564C;
const XAPP: u32 = 0x5050_4158;
const DATA_START: usize = 0x200;
pub const TAIL_SIZE: usize = 0x1000;
/// A section's FOT offset plus this is its flash address.
const FLASH_BASE: usize = 0x1E00;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Official,
    Patched,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Official => "official",
            Kind::Patched => "usb-volume-v2",
        }
    }
}

#[derive(Debug)]
pub struct Decoded {
    pub app: Vec<u8>,
    /// Padded to whole blocks.
    pub resources: Vec<u8>,
    pub boot: Vec<u8>,
    table: Vec<u8>,
    code: Section,
    pub res: Section,
}

pub fn sha256(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

fn byte_sum_is_zero(data: &[u8]) -> bool {
    data.iter().fold(0u8, |sum, b| sum.wrapping_add(*b)) == 0
}

/// The tail without its personalized fields, which the checksums exclude.
fn normalized_tail(tail: &[u8]) -> Vec<u8> {
    let mut result = tail.to_vec();
    result[0x152..0x158].fill(0);
    result[0x227..0x24F].fill(0);
    result
}

pub fn container_checksums(data: &[u8]) -> [u16; 4] {
    let tail = normalized_tail(&data[data.len() - TAIL_SIZE..]);
    [
        crc16(&tail[..0x200], 0xFFFF),
        crc16(&tail[0x200..0x400], 0xFFFF),
        crc16(&data[DATA_START..data.len() - TAIL_SIZE - 512], 0xFFFF),
        crc16(&tail, 0xFFFF),
    ]
}

fn decode_padded(data: &[u8], sec: &Section, key: u32, end: usize) -> Result<Vec<u8>, String> {
    let mut plain = decode_section(data, sec, key)?;
    let start = sec.offset;
    // Even unused CRC slots have defined values, seeded with their flash address.
    for offset in (start + 16 + sec.blocks * 2..start + sec.header_size).step_by(2) {
        ensure(
            u16_at(data, offset) == crc16(&data[start..offset], (offset + FLASH_BASE) as u16),
            format!("{}: filler CRC mismatch at {offset:#x}", sec.name),
        )?;
    }
    for index in sec.blocks..(end - start - sec.header_size) / 512 {
        let offset = start + sec.header_size + index * 512;
        let checksum = u16_at(data, start + 16 + index * 2);
        let block = crypt(&data[offset..offset + 512], key ^ checksum as u32);
        ensure(block == [0; 512], format!("{}: nonzero padding", sec.name))?;
        plain.extend(block);
    }
    Ok(plain)
}

pub fn validate(data: &[u8], expected_crc32: Option<u32>) -> Result<Decoded, String> {
    let release = RELEASES.into_iter().find(|r| r.size == data.len()).ok_or("Unsupported FOT length")?;
    let tail_start = data.len() - TAIL_SIZE;
    let data_end = tail_start - 512;
    ensure(
        data[..4] == *b"FOT\0" && u32_at(data, 4) as usize == data.len() - 8,
        "Invalid FOT magic/size",
    )?;
    ensure(u16_at(data, 0xFE) == crc16(&data[..0xFE], 0xFFFF), "FOT header CRC mismatch")?;
    ensure(data[8..16] == [0xC9, 0xCE, 0xC6, 0xCF, 0x30, 0, 0, 0], "Unsupported INFO layout")?;
    ensure(data[0x10..0x18] == *b"QUEN\x01\0\0\0", "Unsupported chip")?;
    ensure(data[0x20..0x24] == [0x85, 0x16, 0x64, 0x04], "Unsupported hardware ID")?;
    ensure(data[0x64..0x6C] == [0xC4, 0xC1, 0xD4, 0xC1, 0x18, 0, 0, 0], "Unsupported DATA layout")?;
    let offsets = [DATA_START, data_end - DATA_START, data_end, tail_start, 0x100, 0x100];
    ensure(
        offsets.iter().enumerate().all(|(i, &v)| u32_at(data, 0x6C + i * 4) as usize == v),
        "Unsupported DATA offsets",
    )?;
    ensure(data[data_end..tail_start] == data[..512], "Repeated FOT header mismatch")?;
    ensure(
        data[0x100] == 1 && byte_sum_is_zero(&data[0x100..0x152]),
        "Patch-table count/checksum mismatch",
    )?;
    ensure(
        u32_at(data, 0x102) == 0x152 && data[0x106..0x108] == [6, 4] && u16_at(data, 0x108) == 0xE037,
        "Unsupported patch-table range",
    )?;

    let tail = &data[tail_start..];
    ensure(
        tail[0x100..0x10A] == [0x49, 0x4E, 0x46, 0x4F, 0x01, 0x00, 0x3F, 0x01, 0x28, 0x00],
        "Unsupported tail INFO layout",
    )?;
    ensure(
        tail[0xC0..0xC4] == [0xC4, 0xCF, 0xD7, 0xCE] && byte_sum_is_zero(&tail[0xC0..0x100]),
        "DOWN table checksum mismatch",
    )?;
    ensure(
        byte_sum_is_zero(&normalized_tail(tail)[0x100..0x24F]),
        "Normalized INFO additive checksum mismatch",
    )?;
    ensure(
        container_checksums(data).iter().enumerate().all(|(i, &v)| u16_at(data, 0x38 + i * 2) == v),
        "FOT INFO CRC mismatch",
    )?;

    let code = section(data, DATA_START, "XCOD")?;
    let res = section(data, DATA_START + 0xC00 + release.code_size, "XRES")?;
    ensure(
        (code.header_size, code.size, res.header_size, res.size)
            == (0xC00, release.code_size, release.resource_header_size, release.resource_size),
        "Unsupported section sizes",
    )?;
    let app = decode_padded(data, &code, CODE_KEY, res.offset)?;
    let resources = decode_padded(data, &res, 0, data_end)?;
    check_resources(&resources[..res.size])?;

    let boot_header = crypt(&tail[..0x40], LVMG);
    ensure(
        boot_header[..12] == [0x5A, 0x01, 0x00, 0xA5, 0x51, 0x55, 0x45, 0x4E, 0x01, 0, 0, 0],
        "Invalid boot header magic/chip/flags",
    )?;
    ensure(
        u16_at(&boot_header, 0x3E) == crc16(&boot_header[..0x3E], 0xFFFF),
        "Boot header CRC mismatch",
    )?;
    ensure(
        [0x10800, 0x10800, 0x400, 0xC00].iter().enumerate().all(|(i, &v)| u32_at(&boot_header, 0xC + i * 4) == v),
        "Unsupported bootstrap layout",
    )?;
    let boot_crc = u16_at(&boot_header, 0x1C);
    let boot: Vec<u8> = (0x400..0x1000)
        .step_by(512)
        .flat_map(|offset| {
            let key = LVMG ^ (boot_crc as u32 * 0x10001) ^ (offset / 512 - 1) as u32;
            crypt(&tail[offset..offset + 512], key)
        })
        .collect();
    ensure(crc16(&boot, 0xFFFF) == boot_crc, "Bootstrap code CRC mismatch")?;

    let table_crc = u16_at(tail, 0x80);
    let table = crypt(&tail[0x40..0x80], XAPP ^ (table_crc as u32 * 0x10001));
    ensure(crc16(&table, 0xFFFF) == table_crc, "Region table CRC mismatch")?;
    let region = |at: usize, start: usize, size: usize, crc: u16, kind: u8| {
        u32_at(&table, at) as usize == start
            && u32_at(&table, at + 4) as usize == size
            && u32_at(&table, at + 8) == 0
            && u16_at(&table, at + 12) == crc
            && table[at + 14] == kind
            && table[at + 15] == 1
    };
    ensure(region(0, 0x2000, app.len(), crc16(&app, 0xFFFF), 0), "Code region entry/CRC mismatch")?;
    ensure(
        region(16, res.offset + FLASH_BASE, res.size, crc16(&resources, 0xFFFF), 1),
        "Resource region entry/CRC mismatch",
    )?;
    ensure(table[32..] == [0; 32], "Unexpected extra regions")?;
    if let Some(expected) = expected_crc32 {
        ensure(crc32(data) == expected, "Download CRC32 mismatch")?;
    }
    Ok(Decoded { app, resources, boot, table, code, res })
}

fn encode_section(template: &[u8], sec: &Section, key: u32, plain: &[u8]) -> Vec<u8> {
    let mut result = template[sec.offset..sec.offset + sec.header_size].to_vec();
    for (index, offset) in (16..sec.header_size).step_by(2).enumerate() {
        let checksum = if index < sec.blocks {
            crc16(&plain[index * 512..(index + 1) * 512], (index + 1) as u16)
        } else {
            crc16(&result[..offset], (sec.offset + offset + FLASH_BASE) as u16)
        };
        put_u16(&mut result, offset, checksum);
    }
    for (index, block) in plain.chunks(512).enumerate() {
        let checksum = u16_at(&result, 16 + index * 2);
        result.extend(crypt(block, key ^ checksum as u32));
    }
    result
}

pub fn rebuild(template: &[u8], decoded: &Decoded, app: &[u8]) -> Result<Vec<u8>, String> {
    ensure(app.len() == decoded.app.len(), "App size must be unchanged")?;
    let tail_start = template.len() - TAIL_SIZE;
    let data_end = tail_start - 512;
    let mut result = template[..DATA_START].to_vec();
    result.extend(encode_section(template, &decoded.code, CODE_KEY, app));
    ensure(result.len() == decoded.res.offset, "Rebuilt code section has the wrong size")?;
    result.extend(encode_section(template, &decoded.res, 0, &decoded.resources));
    ensure(result.len() == data_end, "Rebuilt resource section has the wrong size")?;
    result.extend_from_slice(&template[data_end..]);

    let mut table = decoded.table.clone();
    put_u16(&mut table, 12, crc16(app, 0xFFFF));
    let table_crc = crc16(&table, 0xFFFF);
    let table = crypt(&table, XAPP ^ (table_crc as u32 * 0x10001));
    result[tail_start + 0x40..tail_start + 0x80].copy_from_slice(&table);
    put_u16(&mut result, tail_start + 0x80, table_crc);
    for (i, checksum) in container_checksums(&result).into_iter().enumerate() {
        put_u16(&mut result, 0x38 + i * 2, checksum);
    }
    let header_crc = crc16(&result[..0xFE], 0xFFFF);
    put_u16(&mut result, 0xFE, header_crc);
    result.copy_within(..512, data_end);
    Ok(result)
}

fn lookup(data: &[u8]) -> Result<(&'static Release, Kind), String> {
    let digest = sha256(data);
    for release in RELEASES.into_iter().filter(|r| r.size == data.len()) {
        if digest == release.stock_sha256 {
            return Ok((release, Kind::Official));
        }
        if digest == release.patched_sha256 {
            return Ok((release, Kind::Patched));
        }
    }
    Err("Unknown firmware size or SHA-256; only reviewed images are accepted".into())
}

fn expected_crc32(release: &Release, kind: Kind) -> u32 {
    match kind {
        Kind::Official => release.stock_crc32,
        Kind::Patched => release.patched_crc32,
    }
}

/// Requires an exact reviewed image, then checks its structure too.
pub fn identify(data: &[u8]) -> Result<(&'static Release, Kind), String> {
    let (release, kind) = lookup(data)?;
    validate(data, Some(expected_crc32(release, kind)))?;
    Ok((release, kind))
}

pub fn apply_volume_patch(app: &[u8], internal_version: &str) -> Result<Vec<u8>, String> {
    let build = feedback::BUILDS
        .iter()
        .find(|build| build.internal_version == internal_version)
        .ok_or("No patch for this firmware")?;
    for &(start, end) in build.caves {
        ensure(
            app.get(start..end).is_some_and(|cave| cave.iter().all(|&b| b == 0)),
            format!("Unexpected code padding at {start:#x}"),
        )?;
    }
    let mut result = app.to_vec();
    for patch in build.patches {
        let range = patch.offset..patch.offset + patch.code.len();
        ensure(
            app.get(range.clone()).is_some_and(|site| sha256(site) == patch.expected),
            format!("Unexpected patch site at {:#x}", patch.offset),
        )?;
        result[range].copy_from_slice(patch.code);
    }
    Ok(result)
}

/// The reviewed patched image of an official one.
pub fn patch_volume(stock: &[u8]) -> Result<Vec<u8>, String> {
    let (release, kind) = lookup(stock)?;
    ensure(kind == Kind::Official, "Patching requires supported official firmware")?;
    let original = validate(stock, Some(release.stock_crc32))?;
    ensure(
        rebuild(stock, &original, &original.app)? == stock,
        "Unmodified repack is not byte-identical",
    )?;
    let app = apply_volume_patch(&original.app, release.internal_version)?;
    let patched = rebuild(stock, &original, &app)?;
    ensure(
        sha256(&patched) == release.patched_sha256,
        "Patched firmware does not match the reviewed output",
    )?;
    let result = validate(&patched, Some(release.patched_crc32))?;
    ensure(result.app == app, "Repacked application mismatch")?;
    ensure(
        result.resources == original.resources && result.boot == original.boot,
        "Resources/bootstrap changed",
    )?;
    Ok(patched)
}
