//! The heap the 615.71.09 CPU-RM reports for an AD10x GPU run by GSP-RM (Linux, PMA): `NV2080_CTRL_FB_INFO_INDEX_
//! HEAP_SIZE` is `pmaGetTotalMemory` (mem_mgr_gm107.c `_fbGetFbInfos`), the sum of the PMA regions, and CUDA reports
//! that sum as the device's total memory.
//!
//! How the CPU-RM gets there from GSP-RM's region table (static info `fbRegionInfoParams`):
//! * `memmgrInitBaseFbRegions_FWCLIENT` (mem_mgr_gsp_client.c) copies the regions; one with `reserved != 0` is a
//!   reserved region as a whole (`bRsvdRegion`), the others make up `fbUsableMemSize`;
//! * `memmgrCalcReservedFbSpace` (mem_mgr.c) sizes the CPU-RM reserved heap with `memmgrCalcReservedFbSpaceHal_GM107`
//!   ([`reserved_heap`]) and books it on the fastest non-reserved, non-protected region large enough to hold it
//!   (`bPreferSlowRegion` is false on Linux, so the slow part joins the fast one);
//! * `memmgrRegionSetupCommon` (mem_mgr_regions.c) splits that block off the top of the region as an internal-heap
//!   region;
//! * `memmgrPmaRegisterRegions` (mem_mgr.c) registers every region that is neither reserved nor internal.
//!
//! [`reserved_heap`] holds the parts of `memmgrCalcReservedFbSpaceHal_GM107` that apply to a GSP client on Linux:
//! the circular buffer (1 MiB, fast), USERD (2 MiB, `memmgrGetUserdReservedFbSpace_GM107`), runlist entries
//! (4096 * 8 * 7 * 2, `_GM107`), small and big page PTEs for the whole usable FB (`!RMCFG_FEATURE_PLATFORM_GSP`;
//! 4 KiB pages, 64 KiB big pages: `kgmmuGetMaxBigPageSize_GM107` returns 128 KiB only with per-VA-space big pages,
//! which kern_gmmu.c `_kgmmuInitRegistryOverrides` leaves off without `RmDisableBigPagePerAddressSpace`, so it returns
//! `defaultBigPageSize`, 64 KiB on AD10x in g_kern_gmmu_nvoc.c), the maximum context size (`memmgrGetMaxContextSize_
//! AD102` -> `_GA100` -> `_TU102`: 32 MiB with PMA plus 7 MiB for CeUtils; the GA100 100 MiB applies to GSP-RM only),
//! 1 MiB for UVM (`memmgrCalcReservedFbSpaceForUVM_GM107`), and the MMU fault buffers (0: both are in system memory
//! without confidential compute, `kgmmuFaultBufferGetAddressSpace`); no registry increase, no attribute buffer
//! (`memmgrGetGrHeapReservationSize_b2b553`), no fault method buffers (GSP-RM's). The sum is rounded up to 64 KiB.
//!
//! [`reserved_heap`] also takes the user register access map (`pGpu->userRegisterAccessMapSize`, what GSP-RM answers
//! to `NV2080_CTRL_CMD_INTERNAL_GPU_GET_USER_REGISTER_ACCESS_MAP`; 512 KiB on the RTX 4090 [O]).
//!
//! Not yet accounted, both seen in the stock reservation table (`tools/probe_fb_stats.py`, `NV2080_CTRL_CMD_FB_
//! STATS_GET`) [O] on the RTX 4090 (ECC off, GSP-RM region 0x61e0000..0x5f242ffff under nvidia_rs), whose stock
//! total is 0x5e6010000:
//! * the CPU-RM reserved memory (`memmgrPreInitReservedMemory_GM107`: display instance memory, BAR1/BAR2 instance
//!   blocks, BAR2 page directories and tables, 64 KiB aligned), its own region at the top of the last usable region
//!   (`CPU_RM_RESERVED`): 0x30000 [O];
//! * GSP-RM's console region: stock sends the UEFI console size (`rm_get_uefi_console_size`, NVGMC_SI_CONSOLE_MEM_
//!   SIZE), and GSP-RM's usable region then starts 0x3c0000 higher (stock 0x65a0000); this shrinks `usable`.
//!
//! With these the stock parts are reproduced exactly: PTEs 0x3256000 for stock's usable size, circular buffer,
//! USERD, runlists, contexts, access map and UVM sum to 0x5e50000 after rounding, the stock reserved heap [O].

use crate::gpu::gsp_gmc::FbRegion;

const MIB: u64 = 1 << 20;
const PAGE_64K: u64 = 0x1_0000;
/// `kgmmuGetMaxBigPageSize_GM107` -> `defaultBigPageSize` (AD10x, per-VA-space big pages off).
const BIG_PAGE: u64 = 0x1_0000;

const fn round_up(x: u64, a: u64) -> u64 {
    x.div_ceil(a) * a
}

/// `memmgrCalcReservedFbSpaceHal_GM107` for an AD10x GSP client on Linux: the CPU-RM reserved heap (fast + slow)
/// for `usable` bytes of non-reserved video memory and a user register access map of `access_map` bytes
/// (`pGpu->userRegisterAccessMapSize`, 0 when GSP-RM reports none), capped at half of `usable`.
pub const fn reserved_heap(usable: u64, access_map: u64) -> u64 {
    let fast = MIB; // circular buffer & fudge
    let small_pte = round_up(usable / 0x1000 * 8, 0x1000);
    let big_pte = round_up(usable / BIG_PAGE * 8, 0x1000);
    let userd = 2 * MIB;
    let runlist = 4096 * 8 * 7 * 2;
    let max_context = 32 * MIB + 7 * MIB;
    let uvm = MIB;
    let fault_buffers = 0;
    // the access map is added last, before the capping (`kgraphicsDoesUcodeSupportPrivAccessMap`: true on every GSP
    // chip, g_kernel_graphics_nvoc.c)
    let slow =
        userd + runlist + small_pte + big_pte + max_context + uvm + fault_buffers + access_map;
    let (fast, slow) = if fast + slow > usable / 2 {
        // `*rsvdFastSize * fbUsableMemSize / 2 / (*rsvdFastSize + *rsvdSlowSize)`, left to right
        let f = fast.saturating_mul(usable) / 2 / (fast + slow);
        (f, usable / 2 - f)
    } else {
        (fast, slow)
    };
    // !bPreferSlowRegion: everything in the fast region, rounded to 64 KiB
    round_up(fast + slow, PAGE_64K)
}

fn size(r: &FbRegion) -> u64 {
    r.limit.saturating_sub(r.base).saturating_add(1)
}

/// The two numbers of GSP-RM's region table that `pmaGetTotalMemory` depends on: the size of the non-reserved
/// regions (`fbUsableMemSize`) and of the largest of them that may hold the reserved heap (not protected). Kept
/// instead of the total because the access map that the reserved heap includes is only known once GSP-RM answers
/// controls. All zero: no region table (580).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PmaRegions {
    pub usable: u64,
    pub largest: u64,
}

impl PmaRegions {
    /// `None` without a usable region.
    pub fn of(regions: &[FbRegion]) -> Option<Self> {
        // GSP-RM's region table: a sum past u64 is a table the RM never builds, not a panic in the kernel
        let usable: u64 = regions
            .iter()
            .filter(|r| r.reserved == 0 && r.limit > r.base)
            .map(size)
            .try_fold(0u64, |acc, n| acc.checked_add(n))?;
        if usable == 0 {
            return None;
        }
        let largest = regions
            .iter()
            .filter(|r| r.reserved == 0 && !r.protected && r.limit > r.base)
            .map(size)
            .max()
            .unwrap_or(0);
        Some(Self { usable, largest })
    }

    /// `pmaGetTotalMemory` after the CPU-RM's region setup: the usable size minus the reserved heap, which
    /// `memmgrCalcReservedFbSpace` books on the fastest non-reserved, non-protected region that holds it (so it is
    /// carved whenever the largest such region does); nothing is carved when none does. 0 without a region table.
    pub const fn total(&self, access_map: u64) -> u64 {
        if self.usable == 0 {
            return 0;
        }
        let reserve = reserved_heap(self.usable, access_map);
        if self.largest >= reserve {
            self.usable - reserve
        } else {
            self.usable
        }
    }
}

#[cfg(test)]
#[path = "fb_heap_gmc_tests.rs"]
mod tests;
