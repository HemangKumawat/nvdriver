//! Selected GPU+8b8: PCI device-ID comparison against the owned ROM image.
//! _nv060058 reads ROM word18h, then word(pointer+6). Its formatter zeroes a
//! word on range error and the getter ignores that status, so both reads still
//! occur. Missing/disabled image services do not initialize the original
//! scratch value; Rust refuses those unproven states instead of inventing IDs.
use nv_rs_abi::NvStatus;
#[derive(Clone, Copy)]
pub struct Images<'a> {
    /// Current primary GPU+20c8 ROM view (base+2e8/length+2f0).
    pub primary: Option<&'a [u8]>,
    /// Alternate GPU+20d0 view (base+130/length+138), only if primary absent.
    pub fallback: Option<&'a [u8]>,
    pub read_disabled_50: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Comparison {
    pub rom_device: u16,
    pub status: NvStatus,
}
fn word_or_zero(image: &[u8], offset: usize) -> u16 {
    crate::le::get::u16(image, offset).unwrap_or(0)
}
/// Owned views have exactly the original declared lengths and cover valid
/// backing. A present but empty primary has priority over a valid fallback.
pub fn device_id(images: Images<'_>) -> Result<u16, NvStatus> {
    if images.read_disabled_50 {
        return Err(NvStatus(0x6d));
    }
    let image = images.primary.or(images.fallback).ok_or(NvStatus(0x57))?;
    let pointer = usize::from(word_or_zero(image, 0x18));
    Ok(word_or_zero(image, pointer + 6))
}
pub fn compare(pci_device: u16, images: Images<'_>) -> Result<Comparison, NvStatus> {
    let rom_device = device_id(images)?;
    Ok(Comparison {
        rom_device,
        status: if rom_device == pci_device {
            NvStatus::OK
        } else {
            NvStatus(0x40)
        },
    })
}
#[cfg(test)]
#[path = "pf_pcirom_tests.rs"]
mod tests;
