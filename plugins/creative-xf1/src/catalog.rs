//! The reviewed firmware. An explicit allowlist: a "latest" feed never adds to it.

#[derive(Debug, PartialEq, Eq)]
pub struct Release {
    pub version: &'static str,
    pub internal_version: &'static str,
    pub filename: &'static str,
    pub url: &'static str,
    pub size: usize,
    pub code_size: usize,
    pub resource_size: usize,
    pub resource_header_size: usize,
    pub stock_sha256: &'static str,
    pub patched_sha256: &'static str,
    pub stock_crc32: u32,
    pub patched_crc32: u32,
    /// bcdDevice in this release's USB device descriptor, as rusb reads it.
    pub usb_revision: (u8, u8, u8),
}

pub static RELEASE_1_1: Release = Release {
    version: "1.1.260703.1630",
    internal_version: "20D38E18",
    filename: "MF1730_20D38E18.fot",
    url: "https://files.creative.com/creative/bin/firmware/fwureleases/MF1730/zifs/fc00/MF1730_20D38E18.fot",
    size: 979968,
    code_size: 0xAE800,
    resource_size: 0x3E400,
    resource_header_size: 0x400,
    stock_sha256: "dc4c1e5fae2667eb08bf80713f55b9180b3f9dad40ec03e571e19bd1b0b111f0",
    patched_sha256: "87e4a54b687b4e25136b7abcad590fdac09ff2f34caf9d7dcd69270e1364f16e",
    stock_crc32: 0xCF4D0F18,
    patched_crc32: 0x8DE1D8C4,
    usb_revision: (10, 5, 0),
};

/// The release that Flash installs.
pub static RELEASE: Release = Release {
    version: "1.2.261125.1730",
    internal_version: "2155E638",
    filename: "MF1730_2155E638.fot",
    url: "https://files.creative.com/creative/bin/firmware/fwureleases/MF1730/zifs/fc00/MF1730_2155E638.fot",
    size: 947200,
    code_size: 0xA3200,
    resource_size: 0x41400,
    resource_header_size: 0x600,
    stock_sha256: "30f9cbeecaea0f80ae4e804f682c9fff989b2a89e2dde0b6993492224fae8c35",
    patched_sha256: "91cca3de1cd84d3e69fa449c5ca7a06ef7e70a2f8b7b7ce1b0c10a97f9c92be4",
    stock_crc32: 0x4DCA796E,
    patched_crc32: 0xBA1E9B3D,
    usb_revision: (11, 0, 0),
};

pub static RELEASES: [&Release; 2] = [&RELEASE, &RELEASE_1_1];

pub fn find(version: &str) -> Option<&'static Release> {
    RELEASES.into_iter().find(|release| release.version == version)
}
