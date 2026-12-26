//! BAR2 word and byte access through the PCI adapter, shared by the ACR load, the PMU start and the
//! BAR2 setup of the native bring-up. A failed adapter access is `NvStatus(0xffff)`, as each of them
//! reported it before.

use core::ffi::c_void;
use nv_rs_abi::NvStatus;

unsafe extern "C" {
    fn nv_rs_pci_bar2_read32(pci: *mut c_void, offset: u64, value: *mut u32) -> i32;
    fn nv_rs_pci_bar2_write32(pci: *mut c_void, offset: u64, value: u32) -> i32;
}

#[cfg(test)]
static TEST_READS: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
#[cfg(test)]
static TEST_WRITES: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// One 32-bit read at `offset` in BAR2.
pub(crate) fn read32(pci: *mut c_void, offset: u32) -> Result<u32, NvStatus> {
    #[cfg(test)]
    TEST_READS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    let mut value = 0;
    // SAFETY: Crate callers pass a valid `nv_rs_pci` token (or null, which
    // `nv_rs_pci_bar2_read32` rejects with `-EINVAL`), `&mut value` is a valid
    // aligned stack `u32`, and the C helper validates alignment and BAR2 bounds
    // under `p->access`.
    match unsafe { nv_rs_pci_bar2_read32(pci, u64::from(offset), &mut value) } {
        0 => Ok(value),
        _ => Err(NvStatus(0xffff)),
    }
}

/// One 32-bit write at `offset` in BAR2.
pub(crate) fn write32(pci: *mut c_void, offset: u32, value: u32) -> Result<(), NvStatus> {
    #[cfg(test)]
    TEST_WRITES.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    // SAFETY: Crate callers pass a valid `nv_rs_pci` token (or null, which
    // `nv_rs_pci_bar2_write32` rejects with `-EINVAL`), and the C helper
    // validates 4-byte alignment and BAR2 bounds under `p->access`.
    match unsafe { nv_rs_pci_bar2_write32(pci, u64::from(offset), value) } {
        0 => Ok(()),
        _ => Err(NvStatus(0xffff)),
    }
}

/// Verifies that every byte in `[offset, offset + count)` fits in a 32-bit BAR2 offset
/// before issuing any read or write.
fn check_range(offset: u32, count: usize) -> Result<(), NvStatus> {
    let Some(last_delta) = count.checked_sub(1) else {
        return Ok(());
    };
    let last_delta = u32::try_from(last_delta).map_err(|_| NvStatus(0xffff))?;
    offset.checked_add(last_delta).ok_or(NvStatus(0xffff))?;
    Ok(())
}

/// Stores `count` bytes from `offset`, byte `i` being `byte(i)`. The original stores bytes (`rep movsb`);
/// framebuffer memory holds the same bytes after whole-word stores, with the bytes outside the range read
/// first.
pub(crate) fn store_bytes(
    pci: *mut c_void,
    offset: u32,
    count: usize,
    mut byte: impl FnMut(usize) -> u8,
) -> Result<(), NvStatus> {
    check_range(offset, count)?;
    let mut done = 0;
    while done < count {
        let at = offset + done as u32;
        let lead = (at & 3) as usize;
        let take = (4 - lead).min(count - done);
        let mut word = [0u8; 4];
        if take != 4 {
            nv_rs_core::le::idx::put_u32(&mut word, 0, read32(pci, at & !3)?);
        }
        for index in 0..take {
            word[lead + index] = byte(done + index);
        }
        write32(pci, at & !3, nv_rs_core::le::idx::u32(&word, 0))?;
        done += take;
    }
    Ok(())
}

/// Reads `bytes.len()` bytes from `offset` with whole-word reads.
pub(crate) fn load_bytes(pci: *mut c_void, offset: u32, bytes: &mut [u8]) -> Result<(), NvStatus> {
    check_range(offset, bytes.len())?;
    let mut done = 0;
    while done < bytes.len() {
        let at = offset + done as u32;
        let lead = (at & 3) as usize;
        let take = (4 - lead).min(bytes.len() - done);
        let mut word = [0u8; 4];
        nv_rs_core::le::idx::put_u32(&mut word, 0, read32(pci, at & !3)?);
        for index in 0..take {
            bytes[done + index] = word[lead + index];
        }
        done += take;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::Ordering;

    fn reset_io_counts() {
        TEST_READS.store(0, Ordering::Relaxed);
        TEST_WRITES.store(0, Ordering::Relaxed);
    }

    fn io_counts() -> (usize, usize) {
        (
            TEST_READS.load(Ordering::Relaxed),
            TEST_WRITES.load(Ordering::Relaxed),
        )
    }

    #[test]
    fn check_range_accepts_in_bounds_and_empty_ranges() {
        assert_eq!(check_range(u32::MAX, 0), Ok(()));
        assert_eq!(check_range(u32::MAX, 1), Ok(()));
        assert_eq!(check_range(0xffff_fffc, 4), Ok(()));
        assert_eq!(check_range(0, 1), Ok(()));
    }

    #[test]
    fn check_range_rejects_u32_overflow_and_oversized_counts() {
        assert_eq!(check_range(u32::MAX, 2), Err(NvStatus(0xffff)));
        assert_eq!(check_range(0xffff_fffe, 4), Err(NvStatus(0xffff)));
        if usize::BITS > 32 {
            assert_eq!(check_range(0, (u32::MAX as usize) + 2), Err(NvStatus(0xffff)));
        }
    }

    #[test]
    fn store_and_load_reject_overflow_and_skip_empty_without_bar2_io() {
        let mut buf = [0x5au8; 4];

        reset_io_counts();
        assert_eq!(
            store_bytes(core::ptr::null_mut(), 0xffff_fffe, 4, |_| unreachable!()),
            Err(NvStatus(0xffff))
        );
        assert_eq!(io_counts(), (0, 0));

        reset_io_counts();
        assert_eq!(
            load_bytes(core::ptr::null_mut(), 0xffff_fffe, &mut buf),
            Err(NvStatus(0xffff))
        );
        assert_eq!(io_counts(), (0, 0));
        assert_eq!(buf, [0x5a; 4]);

        reset_io_counts();
        assert_eq!(
            store_bytes(core::ptr::null_mut(), u32::MAX, 0, |_| unreachable!()),
            Ok(())
        );
        assert_eq!(load_bytes(core::ptr::null_mut(), u32::MAX, &mut []), Ok(()));
        assert_eq!(io_counts(), (0, 0));

        // Sanity-check that in-bounds requests actually reach the FFI layer and increment
        // the counters, so the zero-count assertions above cannot pass vacuously.
        reset_io_counts();
        assert_eq!(
            store_bytes(core::ptr::null_mut(), 0xffff_fffc, 4, |_| 0),
            Err(NvStatus(0xffff))
        );
        assert_eq!(io_counts(), (0, 1));

        reset_io_counts();
        assert_eq!(
            load_bytes(core::ptr::null_mut(), 0xffff_fffc, &mut buf),
            Err(NvStatus(0xffff))
        );
        assert_eq!(io_counts(), (1, 0));
    }
}
