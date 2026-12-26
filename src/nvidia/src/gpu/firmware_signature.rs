//! Bounded translation of original016965 signature-word placement. This copies
//! a selected signature; it does not validate that signature or authenticate
//! firmware. Real PMU debug-fuse and ACR signature-version services are required.
#[derive(Clone, Copy)]
pub struct Policy {
    pub debug_fuse: bool,
    pub signature_version: u32,
    pub maximum_version: u32,
    pub signature_count: u8,
    pub signature_bytes: u32,
    pub patch_location: u32,
    pub patch_index: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    ZeroCount,
    SourceBounds,
    DestinationBounds,
    Overflow,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Applied {
    pub words: usize,
    pub version_above_maximum: bool,
}
/// Selected original006035(chip35)+3d8=052308 reads one PMU register.
/// The caller must own the selected PMU and register aperture lifecycle; this
/// read by itself does not authorize Falcon reset or authentication.
pub fn read_debug_fuse<B: super::registers::RegisterIo>(
    io: &mut B,
) -> Result<bool, nv_rs_abi::NvStatus> {
    io.read32(0x10ac08).map(|value| value >> 20 & 1 != 0)
}
/// Preflight all source/destination bounds before any write. Original silently
/// truncates patch_location to a word and signature_bytes to whole signature
/// words; those operations are preserved. Unsafe wrapped indices are rejected.
pub fn apply(
    image: &mut [u8],
    production: &[u8],
    debug: &[u8],
    policy: Policy,
) -> Result<Applied, Error> {
    let count = u32::from(policy.signature_count);
    if count == 0 {
        return Err(Error::ZeroCount);
    }
    let words = policy.signature_bytes / (count * 4);
    let above = count > 1
        && policy.signature_version > policy.maximum_version
        && policy.signature_version != 0;
    let selection = if count <= 1 {
        0
    } else if policy.signature_version == 0 {
        count - 1
    } else if above {
        0
    } else {
        (policy.maximum_version & 255).wrapping_sub(policy.signature_version) & 255
    };
    let source_words = policy
        .patch_index
        .checked_add(selection)
        .and_then(|i| i.checked_mul(words))
        .ok_or(Error::Overflow)?;
    let source_start = (source_words as usize)
        .checked_mul(4)
        .ok_or(Error::Overflow)?;
    let source_len = (words as usize).checked_mul(4).ok_or(Error::Overflow)?;
    let source_end = source_start
        .checked_add(source_len)
        .ok_or(Error::Overflow)?;
    let destination_start = (policy.patch_location >> 2) as usize * 4;
    let destination_end = destination_start
        .checked_add(source_len)
        .ok_or(Error::Overflow)?;
    let source = if policy.debug_fuse { debug } else { production };
    let bytes = source
        .get(source_start..source_end)
        .ok_or(Error::SourceBounds)?;
    let destination = image
        .get_mut(destination_start..destination_end)
        .ok_or(Error::DestinationBounds)?;
    crate::le::idx::copy(destination, bytes);
    Ok(Applied {
        words: words as usize,
        version_above_maximum: above,
    })
}
