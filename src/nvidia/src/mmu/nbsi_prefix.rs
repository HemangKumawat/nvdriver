//! Actual constructed OBJPFM NBSI state, before per-device table initialization.
//! Later ACPI/ROM/cache discovery is a separate mandatory stage.
use super::init::RegistryRead;
use nv_rs_abi::NvStatus;
pub const BYTES: usize = 0x384;
pub const MAX_GPUS: usize = 32;
pub fn initialize(image: &mut [u8; BYTES]) {
    crate::le::idx::zero(image);
    image[0] = 1;
    for offset in [4, 8, 12] {
        crate::le::idx::put_u32(image, offset, 0x811c9dc5);
    }
    for slot in 0..MAX_GPUS {
        crate::le::idx::put_u16(image, 0x40 + slot * 2, 0x3b);
    }
}
/// Original028861 case-folded, alternating-high-bit FNV variant, not ordinary
/// FNV-1a. The complete instruction oracle checks the actual helper and caller.
pub fn element_hash(key: &[u8]) -> u32 {
    if key.is_empty() {
        return 0x811c9dc5;
    }
    let mut hash = 0x811c9dc5u32;
    for (index, byte) in key.iter().copied().enumerate() {
        let upper = if byte.is_ascii_lowercase() {
            byte - 32
        } else {
            byte
        };
        hash = (hash ^ u32::from(upper) ^ (((index as u32) & 1) << 7)).wrapping_mul(0x1000193);
    }
    ((hash >> 20) ^ hash) & 0xfffff
}
/// Read the actual constructed NULL driver-table slot. This must not be used
/// after the owning dispatcher begins that GPU's table initialization.
pub fn read_initial(
    image: &[u8; BYTES],
    index: u32,
    pm_codepath: bool,
    key: &[u8],
) -> Result<RegistryRead, NvStatus> {
    if pm_codepath {
        return Ok(RegistryRead {
            status: NvStatus(0x3f),
            value: 0,
        });
    }
    if index >= MAX_GPUS as u32 {
        return Ok(RegistryRead {
            status: NvStatus(0xffff),
            value: 0,
        });
    }
    let slot = 0x80 + index as usize * 8;
    if image[0] != 1 || image[slot..slot + 8] != [0; 8] {
        return Err(NvStatus(0x40));
    }
    let _hash = element_hash(key);
    Ok(RegistryRead {
        status: NvStatus::NOT_SUPPORTED,
        value: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    include!("nbsi_prefix_vectors.rs");
    #[test]
    fn complete_original_constructed_image_hashes_and_read_statuses() {
        let mut image = [0xa5; BYTES];
        initialize(&mut image);
        assert_eq!(image, IMAGE);
        for (key, hash) in HASHES {
            assert_eq!(element_hash(key.as_bytes()), *hash);
        }
        for (key, index, pm, status, old) in READS {
            let got = read_initial(&image, *index, *pm, key.as_bytes()).unwrap();
            assert_eq!(got.status, NvStatus(*status));
            assert_eq!(*old, 0x12345678);
        }
        image[0x80] = 1;
        assert!(read_initial(&image, 0, false, b"key").is_err());
    }
}
