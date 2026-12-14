//! RM User Shared Data (RUSD, class `0xde` `RM_USER_SHARED_DATA`) of a GPU run by GSP-RM 615.71.09, as the stock
//! kernel-side RM keeps it (`src/kernel/gpu/gpu_user_shared_data.c` of the 615.71.09 open kernel modules).
//!
//! One read-only system-memory buffer per GPU (`gpuCreateRusdMemory_IMPL`, from `memmgrStateInitLocked`):
//! `sizeof(NV00DE_SHARED_DATA)` bytes, cached, zeroed, handed to GSP-RM with
//! `NV2080_CTRL_CMD_INTERNAL_INIT_USER_SHARED_DATA` (`0x2080_0afe`, `{ bInit = TRUE, physAddr }`), followed by
//! `NV2080_CTRL_CMD_INTERNAL_USER_SHARED_DATA_SET_DATA_POLL` (`0x2080_0aff`) with an empty mask and the default
//! interval (`_gpushareddataInitPollingFrequency`). GSP-RM then writes the polled data (clocks, utilisation,
//! power, thermal, ECC, PCIe) into it. Every `0xde` object maps that one buffer (`memConstructCommon` on the
//! GPU's memdesc); the union of the objects' poll masks and the minimum of their intervals is what GSP-RM is told
//! to poll (`_handlePollMaskHelper`). `gpuDestroyRusdMemory_IMPL` sends `0x2080_0afe` with `bInit = FALSE` before
//! GSP-RM unloads.
//!
//! The table below is that state; the SET_DATA_POLL RPC itself is the caller's (`send`). Not modelled: the
//! permanent poll mask of `NV2080_CTRL_CMD_GPU_RUSD_SET_FEATURES` (`0x2080_01eb`, kept in the GPU database and
//! applied while user channels exist), the registry overrides (`RmDebugRusdPolling`, `RMRusdPollingInterval`), and
//! the PMA/BAR1 memory fields the stock CPU-RM writes itself (`pmaMemoryInfo`, `bar1MemoryInfo`): they keep
//! timestamp 0 (`RUSD_TIMESTAMP_INVALID`), so readers fall back to the controls for them.
//!
//! 580.178.04 has the same object with a different `NV00DE_SHARED_DATA` layout (2608 bytes) and a simpler poll
//! protocol (mask only; `pollFrequencyMs` left 0 after init, `gpu_user_shared_data.c` of 580.178.04). nvdriver's 580
//! mode serves 620 userspace through `r620_translate`, whose NVML reads the 3184-byte 620.73.04 layout. There a GPU's
//! buffer is a [`Buffer::shadow`] one, two pages: GSP-RM 580 writes its layout at byte [`SHADOW_GSP_OFFSET`], and
//! the `0xde` objects of R620 userspace map offset 0, which [`refresh_shadow`] fills from it in the 620 layout. 580
//! userspace keeps nvdriver's earlier path (no RUSD data).

use crate::rmapi::memory::OsToken;
use crate::rmapi::slab::{DefaultAlloc, RmAlloc, Slab};
use crate::rmapi::status;
use nv_rs_abi::NvStatus;

/// `RM_USER_SHARED_DATA`.
pub const CLASS: u32 = 0xde;
/// `NV00DE_CTRL_CMD_REQUEST_DATA_POLL` (`{ NvU64 polledDataMask }`).
pub const CMD_REQUEST_DATA_POLL: u32 = 0x00de_0001;
/// `NV00DE_CTRL_CMD_REQUEST_POLL_INTERVAL` (`{ NvU32 pollingIntervalMs }`).
pub const CMD_REQUEST_POLL_INTERVAL: u32 = 0x00de_0002;
/// `NV00DE_RUSD_POLL_*` bitmask bits (`cl00de.h` of 620.85.02).
pub const POLL_CLOCK: u64 = 0x01;
pub const POLL_PERF: u64 = 0x02;
pub const POLL_MEMORY: u64 = 0x04;
pub const POLL_POWER: u64 = 0x08;
pub const POLL_THERMAL: u64 = 0x10;
pub const POLL_PCI: u64 = 0x20;
pub const POLL_FAN: u64 = 0x40;
pub const POLL_PROC_UTIL: u64 = 0x80;
/// Full kernel telemetry mask for native R620 RUSD (zero-RPC hwmon + LLM health introspection).
pub const KERNEL_TELEMETRY_MASK: u64 =
    POLL_CLOCK | POLL_PERF | POLL_MEMORY | POLL_POWER | POLL_THERMAL | POLL_PCI | POLL_FAN;
fn profile() -> &'static crate::profile::Rusd {
    &crate::profile::current().rusd
}
/// `NV2080_CTRL_CMD_INTERNAL_INIT_USER_SHARED_DATA` of the active driver profile (615.71.09: 0x2080_0afe).
pub fn cmd_init_user_shared_data() -> u32 {
    profile().cmd_init
}
/// `NV2080_CTRL_CMD_INTERNAL_USER_SHARED_DATA_SET_DATA_POLL` (615.71.09: 0x2080_0aff).
pub fn cmd_set_data_poll() -> u32 {
    profile().cmd_set_data_poll
}
/// `NV2080_CTRL_CMD_RUSD_GET_SUPPORTED_FEATURES` (615.71.09: 0x2080_01ea; 580 has it at `0x2080_81ea`).
pub fn cmd_get_supported_features() -> u32 {
    profile().cmd_get_supported_features
}
/// `RUSD_FEATURE_NON_POLLING | RUSD_FEATURE_POLLING`: what `subdeviceCtrlCmdRusdGetSupportedFeatures_IMPL` answers
/// for a bare-metal GSP client without confidential computing.
pub const FEATURES_GSP_CLIENT: u32 = 0x1 | 0x2;

/// `sizeof(NV00DE_SHARED_DATA)` of the active driver profile (`cl00de.h`; 3184 in 615.71.09): the length of every
/// `0xde` memory object.
pub fn shared_data_bytes() -> u64 {
    u64::from(profile().shared_data_bytes)
}
/// The pages behind it.
pub fn shared_data_pages() -> u64 {
    shared_data_bytes().div_ceil(0x1000)
}

/// `sizeof(NV00DE_SHARED_DATA)` in 580.178.04 (and 580.196.07) and in 620.73.04 (`cl00de.h`, `[A]`).
pub const SHARED_DATA_BYTES_580: usize = 2608;
pub const SHARED_DATA_BYTES_620: usize = 3184;
/// A shadow buffer: offset 0 is the 620-layout copy the `0xde` objects map, offset 0x1000 the 580 buffer GSP-RM
/// writes. The offset is in bytes, not native pages: on a 64 KiB-page kernel both sit in the first page.
pub const SHADOW_PAGES: u64 = 2;
pub const SHADOW_GSP_OFFSET: usize = 0x1000;

/// The DMA address GSP-RM 580 is given for a shadow buffer whose first byte is at DMA address `base` (the buffer is
/// one DMA-contiguous range): the byte [`refresh_shadow`] reads from, whatever the kernel's page size.
pub fn shadow_gsp_dma(base: u64) -> u64 {
    base + SHADOW_GSP_OFFSET as u64
}

/// The pages and the `0xde` object length of a buffer.
pub fn buffer_pages(shadow: bool) -> u64 {
    if shadow {
        SHADOW_PAGES
    } else {
        shared_data_pages()
    }
}
pub fn object_bytes(shadow: bool) -> u64 {
    if shadow {
        SHARED_DATA_BYTES_620 as u64
    } else {
        shared_data_bytes()
    }
}

/// `RUSD_TIMESTAMP_INVALID`, `RUSD_TIMESTAMP_WRITE_IN_PROGRESS` and `RUSD_SEQ_START` (`cl00de.h`, both releases).
pub const TIMESTAMP_INVALID: u64 = 0;
pub const TIMESTAMP_WRITE_IN_PROGRESS: u64 = u64::MAX;
pub const SEQ_START: u64 = 0xff00_0000_0000_0000;

/// `RUSD_SEQ_DATA_VALID` (580.178.04) / `RusdIsSeqValid` (620.73.04): a timestamp below `RUSD_SEQ_START` other than
/// 0, or an even sequence number at or above it (odd: a write is in progress).
pub fn seq_valid(seq: u64) -> bool {
    if seq >= SEQ_START {
        seq & 1 == 0
    } else {
        seq != TIMESTAMP_INVALID
    }
}

/// The blocks of `NV00DE_SHARED_DATA` whose type is the same in 580.178.04 and 620.73.04: `(580 offset, 620 offset,
/// bytes)`, each starting with its `lastModifiedTimestamp`. Offsets and sizes are `offsetof`/`sizeof` of the two
/// releases' `cl00de.h` (`[A]`; `RUSD_ECC_INFO`'s `ctrl2080ecc.h` structures are unchanged between them). Not here,
/// so they keep timestamp 0 and readers use the controls: `clkPublicDomainInfos` (620 adds `actualClkKHz`, which 580
/// does not provide), and the 620-only `memBankRemap` and `procUtil`.
pub const SHADOW_BLOCKS: [(usize, usize, usize); 20] = [
    (0, 0, 16),        // bar1MemoryInfo
    (16, 16, 24),      // pmaMemoryInfo
    (40, 40, 16),      // shadowErrCont
    (56, 56, 16),      // grInfo
    (96, 112, 1880),   // clkThrottleInfo (620 adds reason bits 9 and 10 only)
    (1976, 1992, 48),  // perfDevUtil
    (2024, 2040, 240), // memEcc
    (2264, 2280, 16),  // perfCurrentPstate
    (2280, 2296, 16),  // powerLimitGpu
    (2296, 2312, 16),  // temperatures[GPU]
    (2312, 2328, 16),  // temperatures[MEMORY]
    (2328, 2344, 16),  // temperatures[BOARD]
    (2344, 2360, 16),  // temperatures[POWER_SUPPLY]
    (2360, 2376, 16),  // temperatures[HBM]
    (2376, 2392, 48),  // memRowRemap
    (2424, 2472, 24),  // avgPowerUsage
    (2448, 2496, 24),  // instPowerUsage
    (2472, 2520, 16),  // powerPolicyStatus
    (2488, 2536, 48),  // pciBusData
    (2536, 2584, 72),  // fanCoolerStatus
];

/// 8-byte loads and stores into a shadow buffer (`SHADOW_PAGES` pages, the GSP-RM page included). The kernel's
/// implementation uses volatile accesses: GSP-RM writes the source and userspace reads the shadow concurrently.
pub trait ShadowIo {
    fn load(&self, offset: usize) -> u64;
    fn store(&mut self, offset: usize, value: u64);
}

/// How often a block is copied again when GSP-RM rewrote it during the copy.
const SHADOW_COPY_ATTEMPTS: u32 = 3;

/// Copies every block GSP-RM 580 has published since the last call from the GSP page into the 620-layout shadow,
/// keeping RUSD's seqlock rules for the shadow's readers (`RusdReadData`): a block's timestamp reads
/// `RUSD_TIMESTAMP_WRITE_IN_PROGRESS` while it is rewritten and its source's timestamp once the copy is known
/// consistent (the source's timestamp did not change across the copy). A source that is unwritten, being written,
/// or unchanged since its last copy is left alone; a block whose source kept changing stays marked in progress for
/// the next call. Returns how many blocks were published.
pub fn refresh_shadow(io: &mut impl ShadowIo) -> u32 {
    use core::sync::atomic::{fence, Ordering};
    let mut published = 0;
    for &(src, dst, bytes) in SHADOW_BLOCKS.iter() {
        let src = SHADOW_GSP_OFFSET + src;
        for _ in 0..SHADOW_COPY_ATTEMPTS {
            let seq = io.load(src);
            fence(Ordering::Acquire);
            if !seq_valid(seq) || seq == io.load(dst) {
                break;
            }
            io.store(dst, TIMESTAMP_WRITE_IN_PROGRESS);
            fence(Ordering::Release);
            for i in (8..bytes).step_by(8) {
                let v = io.load(src + i);
                io.store(dst + i, v);
            }
            fence(Ordering::Acquire);
            if io.load(src) == seq {
                fence(Ordering::Release);
                io.store(dst, seq);
                published += 1;
                break;
            }
        }
    }
    published
}

/// Decoded zero-RPC telemetry snapshot read directly from a native R620 `NV00DE_SHARED_DATA` buffer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RusdTelemetry {
    pub temp_mc: Option<i32>,
    pub power_uw: Option<u64>,
    pub inst_power_uw: Option<u64>,
    pub power_cap_uw: Option<u64>,
    pub gpc_mhz: Option<u32>,
    pub mem_mhz: Option<u32>,
    pub video_mhz: Option<u32>,
    pub gpu_util_pct: Option<u32>,
    pub mem_util_pct: Option<u32>,
    pub nvenc_util_pct: Option<u32>,
    pub nvdec_util_pct: Option<u32>,
    pub pstate: Option<u32>,
    pub throttle_reasons: Option<u32>,
    pub ecc_corrected: Option<u64>,
    pub ecc_uncorrected: Option<u64>,
    pub pcie_gen: Option<u32>,
    pub pcie_corr_errors: Option<u32>,
    pub pcie_fatal_errors: Option<u32>,
    pub fan_rpm_0: Option<u32>,
    pub fan_rpm_1: Option<u32>,
}

/// Reads up to `N` 8-byte words starting at `base + 8` under RUSD's seqlock (`lastModifiedTimestamp` at `base`).
fn read_seqlock_words<const N: usize>(io: &impl ShadowIo, base: usize) -> Option<[u64; N]> {
    use core::sync::atomic::{fence, Ordering};
    for _ in 0..SHADOW_COPY_ATTEMPTS {
        let seq = io.load(base);
        fence(Ordering::Acquire);
        if !seq_valid(seq) {
            if seq == TIMESTAMP_INVALID {
                return None;
            }
            continue;
        }
        let mut words = [0u64; N];
        let mut i = 0usize;
        while i < N {
            words[i] = io.load(base + 8 + i * 8);
            i += 1;
        }
        fence(Ordering::Acquire);
        if io.load(base) == seq {
            return Some(words);
        }
    }
    None
}

/// Lock-free seqlock decode of R620 `NV00DE_SHARED_DATA` (`cl00de.h` of 620.85.02).
/// Offsets match `gcc offsetof(NV00DE_SHARED_DATA, ...)` and [`SHADOW_BLOCKS`].
#[inline(never)]
pub fn read_r620_telemetry(io: &impl ShadowIo) -> RusdTelemetry {
    let mut out = RusdTelemetry::default();

    // clkPublicDomainInfos @ 72: info[0]=GRAPHICS (+8), info[1]=MEMORY (+16), info[2]=VIDEO (+24).
    // Each entry: { u32 targetClkMHz, u32 actualClkKHz }.
    if let Some([gfx, mem, vid]) = read_seqlock_words::<3>(io, 72) {
        let gpc_target = gfx as u32;
        let gpc_actual = (gfx >> 32) as u32;
        let gpc = if gpc_actual != 0 {
            gpc_actual / 1000
        } else {
            gpc_target
        };
        if gpc != 0 {
            out.gpc_mhz = Some(gpc);
        }
        let mem_target = mem as u32;
        let mem_actual = (mem >> 32) as u32;
        let mclk = if mem_actual != 0 {
            mem_actual / 1000
        } else {
            mem_target
        };
        if mclk != 0 {
            out.mem_mhz = Some(mclk);
        }
        let vid_target = vid as u32;
        let vid_actual = (vid >> 32) as u32;
        let vclk = if vid_actual != 0 {
            vid_actual / 1000
        } else {
            vid_target
        };
        if vclk != 0 {
            out.video_mhz = Some(vclk);
        }
    }

    // clkThrottleInfo @ 112: reasonMask @ +8.
    if let Some([w0]) = read_seqlock_words::<1>(io, 112) {
        out.throttle_reasons = Some(w0 as u32);
    }

    // perfDevUtil @ 1992: { gpuPct, memPct } @ +8, engUtil[NVENC] @ +16, engUtil[NVDEC] @ +24.
    if let Some([gm, enc, dec]) = read_seqlock_words::<3>(io, 1992) {
        out.gpu_util_pct = Some((gm as u32).min(100));
        out.mem_util_pct = Some(((gm >> 32) as u32).min(100));
        out.nvenc_util_pct = Some((enc as u32).min(100));
        out.nvdec_util_pct = Some((dec as u32).min(100));
    }

    // memEcc @ 2040: count[TOTAL] = { corrVol @ +8, corrAgg @ +16, uncorrVol @ +24, uncorrAgg @ +32 }.
    if let Some([corr_vol, _corr_agg, uncorr_vol, _uncorr_agg]) = read_seqlock_words::<4>(io, 2040)
    {
        out.ecc_corrected = Some(corr_vol);
        out.ecc_uncorrected = Some(uncorr_vol);
    }

    // perfCurrentPstate @ 2280: currentPstate bitmask @ +8 (0x1 = P0, 0x100 = P8).
    if let Some([w0]) = read_seqlock_words::<1>(io, 2280) {
        let mask = w0 as u32;
        if mask != 0 {
            let idx = mask.trailing_zeros();
            if idx <= 15 {
                out.pstate = Some(idx);
            }
        }
    }

    // powerLimitGpu @ 2296: { requestedmW, enforcedmW } @ +8.
    if let Some([w0]) = read_seqlock_words::<1>(io, 2296) {
        let req_mw = w0 as u32;
        let enf_mw = (w0 >> 32) as u32;
        let mw = if enf_mw != 0 { enf_mw } else { req_mw };
        if mw != 0 {
            out.power_cap_uw = Some(u64::from(mw).saturating_mul(1000));
        }
    }

    // temperatures[GPU=0] @ 2312: NvTemp (24.8 fixed-point deg C) @ +8.
    if let Some([w0]) = read_seqlock_words::<1>(io, 2312) {
        let raw = w0 as u32 as i32;
        let mc = (i64::from(raw) * 1000) >> 8;
        if (-40_000..=150_000).contains(&mc) {
            out.temp_mc = Some(mc as i32);
        }
    }

    // Power draw: prefer avgPowerUsage @ 2472, then powerPolicyStatus.tgpmW @ 2520, then instPowerUsage @ 2496.
    let mut pwr_mw = 0u32;
    if let Some([w0]) = read_seqlock_words::<1>(io, 2472) {
        let avg_gpu = w0 as u32;
        let avg_mod = (w0 >> 32) as u32;
        pwr_mw = if avg_gpu != 0 { avg_gpu } else { avg_mod };
    }
    if let Some([w0]) = read_seqlock_words::<1>(io, 2496) {
        let inst_gpu = w0 as u32;
        let inst_mod = (w0 >> 32) as u32;
        let inst = if inst_gpu != 0 { inst_gpu } else { inst_mod };
        if inst != 0 {
            out.inst_power_uw = Some(u64::from(inst).saturating_mul(1000));
        }
        if pwr_mw == 0 {
            pwr_mw = inst;
        }
    }
    if pwr_mw == 0 {
        if let Some([w0]) = read_seqlock_words::<1>(io, 2520) {
            pwr_mw = w0 as u32;
        }
    }
    if pwr_mw != 0 {
        out.power_uw = Some(u64::from(pwr_mw).saturating_mul(1000));
    }

    // pciBusData @ 2536: data[0..9] @ +8 (cl00de.h:322-330: 0=PCIE_GEN_INFO bits 19:16 = CURR_LEVEL
    // 0..5 -> Gen1..Gen6; 1..5=linecode/crc/nak/l0s/corr; 6=nonfatal, 7=fatal, 8=unsupported_req).
    if let Some([w0, w1, w2, w3, _w4]) = read_seqlock_words::<5>(io, 2536) {
        let raw_gen = w0 as u32;
        let link_gen = if raw_gen == 0 {
            0
        } else {
            ((raw_gen >> 16) & 0xf) + 1
        };
        let corr = ((w0 >> 32) as u32)
            .saturating_add(w1 as u32)
            .saturating_add((w1 >> 32) as u32)
            .saturating_add(w2 as u32)
            .saturating_add((w2 >> 32) as u32);
        let fatal = (w3 >> 32) as u32;
        out.pcie_gen = Some(link_gen);
        out.pcie_corr_errors = Some(corr);
        out.pcie_fatal_errors = Some(fatal);
    }

    // fanCoolerStatus @ 2584: rpmCurr[0..16] @ +8.
    if let Some([w0]) = read_seqlock_words::<1>(io, 2584) {
        out.fan_rpm_0 = Some(w0 as u32);
        out.fan_rpm_1 = Some((w0 >> 32) as u32);
    }

    out
}

/// `NV_REG_STR_RM_RUSD_POLLING_INTERVAL_DEFAULT` (Linux), `_TESLA` and `_MIN` (`nvrm_registry.h`; 500, 100, 100 in
/// 615.71.09).
pub fn poll_interval_default_ms() -> u32 {
    profile().poll_interval_default_ms
}
pub fn poll_interval_tesla_ms() -> u32 {
    profile().poll_interval_tesla_ms
}
pub fn poll_interval_min_ms() -> u32 {
    profile().poll_interval_min_ms
}

/// Both internal parameter blocks are 16 bytes (`NvBool` + `NV_DECLARE_ALIGNED(NvU64)`, and `NvU64` + `NvU32`
/// padded to 8).
pub const INTERNAL_PARAMS_BYTES: usize = 16;

/// `NV2080_CTRL_INTERNAL_INIT_USER_SHARED_DATA_PARAMS`: `bInit` at 0, `physAddr` at 8.
pub fn init_params(init: bool, phys_addr: u64) -> [u8; INTERNAL_PARAMS_BYTES] {
    let mut p = [0u8; INTERNAL_PARAMS_BYTES];
    p[0] = u8::from(init);
    p[8..16].copy_from_slice(&phys_addr.to_le_bytes());
    p
}

/// `NV2080_CTRL_INTERNAL_USER_SHARED_DATA_SET_DATA_POLL_PARAMS`: `polledDataMask` at 0, `pollIntervalMs` at 8.
pub fn set_data_poll_params(req: PollRequest) -> [u8; INTERNAL_PARAMS_BYTES] {
    let mut p = [0u8; INTERNAL_PARAMS_BYTES];
    p[0..8].copy_from_slice(&req.mask.to_le_bytes());
    p[8..12].copy_from_slice(&req.interval_ms.to_le_bytes());
    p
}

/// What GSP-RM is asked to poll.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PollRequest {
    pub mask: u64,
    pub interval_ms: u32,
}

/// A GPU's buffer and its global poll state (`pGpu->userSharedData`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Buffer {
    pub gpu: u32,
    pub pages: OsToken,
    /// A GSP-RM 580 buffer behind a 620-layout shadow ([`SHADOW_PAGES`], [`refresh_shadow`]).
    pub shadow: bool,
    /// `defaultPollingIntervalMs`.
    pub default_interval_ms: u32,
    /// `lastPolledDataMask` and `pollingIntervalMs`: what GSP-RM last accepted.
    pub last_mask: u64,
    /// Permanent kernel-requested poll mask (unioned with userspace `0xde` objects in [`Table::helper`]).
    pub kernel_mask: u64,
    pub interval_ms: u32,
    /// An object went since the last [`Table::reconcile`].
    dirty: bool,
    /// A request may have reached GSP-RM without its answer ([`UNCONFIRMED`]): `last_mask`/`interval_ms` are
    /// then not known to be what GSP-RM polls, so the next request is sent even when it matches them.
    unconfirmed: bool,
    /// Consecutive [`Table::reconcile`] updates of this GPU that failed (refused or unconfirmed).
    reconcile_failures: u8,
}

/// How many consecutive failed reconcile updates of a GPU stay pending: reconcile runs after every escape, so a
/// GSP-RM that keeps refusing or timing out must not cost every later escape an RPC. After that the GPU's next
/// poll request (or a new GSP-RM link) brings the state back.
pub const RECONCILE_RETRIES: u8 = 3;

/// What a poll `send` returns when the request may or may not have reached GSP-RM (the transport failed after
/// it could have been published): unlike a status GSP-RM returned, it is no rejection.
pub const UNCONFIRMED: NvStatus = status::TIMEOUT;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Object {
    gpu: u32,
    client: u32,
    handle: u32,
    /// `GpuUserSharedData::polledDataMask` and `pollingIntervalMs`.
    mask: u64,
    interval_ms: u32,
}

pub struct Table<A: RmAlloc = DefaultAlloc> {
    buffers: Slab<Buffer, 0, A>,
    objects: Slab<Object, 0, A>,
    /// `(gpu, pages)` of buffers whose GPU went while GSP-RM could still write them: never released (a leaked
    /// page set is safe, a reused one is not), so no memory object or export that maps them frees them either.
    retired: Slab<(u32, OsToken), 0, A>,
    /// `NV_ESC_RM_DUP_OBJECT` copies of a `0xde` object (`gpushareddataCanCopy_IMPL`: NV_TRUE): `(client, handle)`
    /// of the copy and `(client, handle)` of the object it shares. A copy is another reference to the same
    /// resource, so its controls act on that object, and the object's state goes only with its last reference.
    aliases: Slab<(u32, u32, u32, u32), 0, A>,
    /// The last key [`Self::add_export_ref`] handed out (client 0, which no RM client handle is).
    export_key: u32,
    /// The `0xde` allocation being constructed comes from R620 or later userspace, the only callers a shadow
    /// buffer's 620 layout is offered to (set by the RM API node around the allocation).
    pub r620_caller: bool,
}

impl<A: RmAlloc> Default for Table<A> {
    fn default() -> Self {
        Self::new()
    }
}

impl<A: RmAlloc> Table<A> {
    pub const fn new() -> Self {
        Self {
            buffers: Slab::new(),
            objects: Slab::new(),
            retired: Slab::new(),
            aliases: Slab::new(),
            export_key: 0,
            r620_caller: false,
        }
    }

    pub fn buffer(&self, gpu: u32) -> Option<Buffer> {
        self.buffers
            .iter()
            .flatten()
            .find(|b| b.gpu == gpu)
            .copied()
    }

    /// Whether `pages` is `gpu`'s buffer, live or retired (objects that map it never release it).
    pub fn is_buffer(&self, gpu: u32, pages: OsToken) -> bool {
        self.buffers
            .iter()
            .flatten()
            .any(|b| b.gpu == gpu && b.pages == pages)
            || self
                .retired
                .iter()
                .flatten()
                .any(|&(g, p)| g == gpu && p == pages)
    }

    /// A buffer taken with [`Self::take_buffer`] that GSP-RM may still write: kept out of every release path.
    /// `false` when there is no room to remember it (the caller then must not free it either).
    pub fn retire(&mut self, gpu: u32, pages: OsToken) -> bool {
        self.retired.insert((gpu, pages)).is_some()
    }

    /// The GPU's buffer leaves the live table while GSP-RM may still write it: it is retired first and only then
    /// taken, so it is never in neither table. Without room to retire it the live record stays (still the buffer
    /// for every release path; a new buffer for the GPU is then refused). `true` when it was retired.
    pub fn retire_buffer(&mut self, gpu: u32) -> bool {
        let Some(b) = self.buffer(gpu) else {
            return false;
        };
        if !self.retire(gpu, b.pages) {
            return false;
        }
        let _ = self.take_buffer(gpu);
        true
    }

    /// The buffer `gpuCreateRusdMemory_IMPL` made for `gpu`; `tesla` is the GPU's `bIsTesla` branding
    /// (`_gpushareddataInitPollingFrequency`: 100 ms for Tesla boards, otherwise the 500 ms default); `shadow` for a
    /// GSP-RM 580 buffer behind a 620-layout shadow.
    pub fn add_buffer(
        &mut self,
        gpu: u32,
        pages: OsToken,
        tesla: bool,
        shadow: bool,
    ) -> Result<(), NvStatus> {
        if self.buffer(gpu).is_some() {
            return Err(status::INVALID_STATE);
        }
        let interval = if tesla {
            poll_interval_tesla_ms()
        } else {
            poll_interval_default_ms()
        };
        self.buffers
            .insert(Buffer {
                gpu,
                pages,
                shadow,
                default_interval_ms: interval,
                last_mask: 0,
                kernel_mask: 0,
                interval_ms: interval,
                dirty: false,
                unconfirmed: false,
                reconcile_failures: 0,
            })
            .map(|_| ())
            .ok_or(status::INSUFFICIENT_RESOURCES)
    }

    /// The GPU went: its buffer leaves the table, the caller releases the pages once nothing maps them.
    pub fn take_buffer(&mut self, gpu: u32) -> Option<Buffer> {
        let slot = self
            .buffers
            .iter()
            .position(|b| b.is_some_and(|b| b.gpu == gpu))?;
        self.buffers.clear_slot(slot)
    }

    /// The poll state of a GSP-RM just linked to the buffer (`_gpushareddataInitPollingFrequency`): it starts from
    /// the empty mask and the default interval, sent as such (the stock init path ignores the result). A GSP-RM
    /// started again under live objects (nvdriver unloads GSP-RM on suspend) is then asked for their union; when it
    /// does not take that request, the update stays pending for [`Self::reconcile`], as a failed one of freed objects.
    pub fn link(
        &mut self,
        gpu: u32,
        mut send: impl FnMut(u32, PollRequest) -> NvStatus,
    ) -> NvStatus {
        let Some(b) = self.buffer_mut(gpu) else {
            return status::NOT_SUPPORTED;
        };
        b.last_mask = 0;
        b.interval_ms = b.default_interval_ms;
        b.dirty = false;
        b.unconfirmed = false; // a GSP-RM just linked has no earlier request
        b.reconcile_failures = 0;
        let _ = send(
            gpu,
            PollRequest {
                mask: 0,
                interval_ms: b.default_interval_ms,
            },
        );
        let st = self.helper(gpu, send);
        if st != status::OK {
            if let Some(b) = self.buffer_mut(gpu) {
                b.dirty = true;
            }
        }
        st
    }

    /// Sets the kernel's own permanent poll mask on `gpu` (e.g. [`KERNEL_TELEMETRY_MASK`] on native R620)
    /// and reconciles the union with GSP-RM so hwmon & LLM health stay warm with zero extra RPCs.
    pub fn set_kernel_poll_mask(
        &mut self,
        gpu: u32,
        mask: u64,
        send: impl FnMut(u32, PollRequest) -> NvStatus,
    ) -> NvStatus {
        let Some(b) = self.buffer_mut(gpu) else {
            return status::NOT_SUPPORTED;
        };
        // Keep the desired kernel mask on failure so subsequent reconciles retry it
        // instead of dropping kernel telemetry for the lifetime of the module.
        b.kernel_mask = mask;
        let st = self.helper(gpu, send);
        if st != status::OK {
            if let Some(b) = self.buffer_mut(gpu) {
                b.dirty = true;
            }
        }
        st
    }

    fn buffer_mut(&mut self, gpu: u32) -> Option<&mut Buffer> {
        self.buffers.iter_mut().flatten().find(|b| b.gpu == gpu)
    }

    fn alias_slot(&self, client: u32, handle: u32) -> Option<usize> {
        self.aliases
            .iter()
            .position(|a| a.is_some_and(|(c, h, _, _)| c == client && h == handle))
    }

    /// The object a handle refers to: itself, or the object a copy of it shares.
    fn resolve(&self, client: u32, handle: u32) -> (u32, u32) {
        match self.alias_slot(client, handle) {
            Some(i) => {
                let (_, _, c, h) = self.aliases.as_slice()[i].expect("alias slot is live");
                (c, h)
            }
            None => (client, handle),
        }
    }

    fn object_slot(&self, client: u32, handle: u32) -> Option<usize> {
        let (client, handle) = self.resolve(client, handle);
        self.objects
            .iter()
            .position(|o| o.is_some_and(|o| o.client == client && o.handle == handle))
    }

    /// `NV_ESC_RM_DUP_OBJECT` of a `0xde` object: `(dst_client, dst_handle)` becomes another reference to the object
    /// `(src_client, src_handle)` refers to. A source that is no RUSD object here needs nothing.
    pub fn add_alias(
        &mut self,
        src_client: u32,
        src_handle: u32,
        dst_client: u32,
        dst_handle: u32,
    ) -> NvStatus {
        let (client, handle) = self.resolve(src_client, src_handle);
        if self.object_slot(client, handle).is_none() {
            return status::OK;
        }
        match self
            .aliases
            .insert((dst_client, dst_handle, client, handle))
        {
            Some(_) => status::OK,
            None => status::INSUFFICIENT_RESOURCES,
        }
    }

    /// The reference an export (`NV0000_CTRL_CMD_OS_UNIX_EXPORT_OBJECT_TO_FD`) holds on a `0xde` object, like the
    /// stock export's own reference to the resource: an alias under a key of its own (client 0), so imports reach
    /// the exported object after its handle was freed or reused. `Ok(None)` for no RUSD object here; the key goes
    /// with [`Self::remove_object`] when the export is replaced or its file closes.
    pub fn add_export_ref(
        &mut self,
        client: u32,
        handle: u32,
    ) -> Result<Option<(u32, u32)>, NvStatus> {
        if self.object_slot(client, handle).is_none() {
            return Ok(None);
        }
        let mut key = self.export_key;
        for _ in 0..=self.aliases.len() + self.objects.len() {
            key = key.wrapping_add(1).max(1);
            let used = self.alias_slot(0, key).is_some()
                || self
                    .objects
                    .iter()
                    .flatten()
                    .any(|o| o.client == 0 && o.handle == key);
            if !used {
                self.export_key = key;
                return match self.add_alias(client, handle, 0, key) {
                    status::OK => Ok(Some((0, key))),
                    st => Err(st),
                };
            }
        }
        Err(status::INSUFFICIENT_RESOURCES)
    }

    /// The GPU of a `0xde` object that maps a buffer.
    pub fn object_gpu(&self, client: u32, handle: u32) -> Option<u32> {
        let slot = self.object_slot(client, handle)?;
        self.objects.as_slice()[slot].map(|o| o.gpu)
    }

    /// `gpushareddataConstruct_IMPL` up to `memConstructCommon`: the object maps the buffer with an empty mask and
    /// the default interval. Its poll mask follows in [`Self::alloc_poll`].
    pub fn add_object(&mut self, gpu: u32, client: u32, handle: u32) -> NvStatus {
        let Some(b) = self.buffer(gpu) else {
            return status::NOT_SUPPORTED;
        };
        match self.objects.insert(Object {
            gpu,
            client,
            handle,
            mask: 0,
            interval_ms: b.default_interval_ms,
        }) {
            Some(_) => status::OK,
            None => status::INSUFFICIENT_RESOURCES,
        }
    }

    /// `gpushareddataDestruct_IMPL`: the object's mask and interval go back to the defaults and the poll state is
    /// computed again, by [`Self::reconcile`] once the free is complete.
    pub fn remove_object(&mut self, client: u32, handle: u32) {
        // a copy goes: the object keeps its other references
        if let Some(i) = self.alias_slot(client, handle) {
            let _ = self.aliases.clear_slot(i);
            return;
        }
        let Some(slot) = self.object_slot(client, handle) else {
            return;
        };
        // the original goes while copies remain: the first copy carries the object on, the others follow it
        let heir = self
            .aliases
            .iter()
            .position(|a| a.is_some_and(|(_, _, c, h)| c == client && h == handle));
        if let Some(i) = heir {
            let (new_client, new_handle, _, _) =
                self.aliases.clear_slot(i).expect("alias slot is live");
            if let Some(o) = self.objects.as_mut_slice()[slot].as_mut() {
                o.client = new_client;
                o.handle = new_handle;
            }
            for a in self.aliases.iter_mut().flatten() {
                if a.2 == client && a.3 == handle {
                    a.2 = new_client;
                    a.3 = new_handle;
                }
            }
            return;
        }
        if let Some(o) = self.objects.clear_slot(slot) {
            if let Some(b) = self.buffer_mut(o.gpu) {
                b.dirty = true;
            }
        }
    }

    /// The allocation's `polledDataMask` (`NV00DE_ALLOC_PARAMETERS`): a non-zero one is stored and sent
    /// (`_handlePollMaskHelper(pGpu, FALSE, FALSE)`). A failure fails the construction; the stock destructor then
    /// returns early (`!bConstructed`), so the object leaves without a poll update.
    pub fn alloc_poll(
        &mut self,
        client: u32,
        handle: u32,
        mask: u64,
        send: impl FnMut(u32, PollRequest) -> NvStatus,
    ) -> NvStatus {
        let Some(slot) = self.object_slot(client, handle) else {
            return status::INVALID_STATE;
        };
        if mask == 0 {
            return status::OK;
        }
        let gpu = match self.objects.as_mut_slice()[slot].as_mut() {
            Some(o) => {
                o.mask = mask;
                o.gpu
            }
            None => return status::INVALID_STATE,
        };
        let st = self.helper(gpu, send);
        if st != status::OK {
            let _ = self.objects.clear_slot(slot);
        }
        st
    }

    /// `gpushareddataCtrlCmdRequestDataPoll_IMPL` (`0xde0001`).
    pub fn request_data_poll(
        &mut self,
        client: u32,
        handle: u32,
        mask: u64,
        send: impl FnMut(u32, PollRequest) -> NvStatus,
    ) -> NvStatus {
        let Some(slot) = self.object_slot(client, handle) else {
            return status::INVALID_STATE;
        };
        let Some(o) = self.objects.as_slice()[slot] else {
            return status::INVALID_STATE;
        };
        // an unchanged mask goes through the helper too: `send_rpc` sends nothing while GSP-RM's confirmed state
        // is the aggregate, and repairs it otherwise (an unconfirmed request, a cleanup out of retries)
        let (gpu, original) = (o.gpu, o.mask);
        if let Some(o) = self.objects.as_mut_slice()[slot].as_mut() {
            o.mask = mask;
        }
        let st = self.helper(gpu, send);
        if st != status::OK {
            if let Some(o) = self.objects.as_mut_slice()[slot].as_mut() {
                o.mask = original;
            }
        }
        st
    }

    /// `gpushareddataCtrlCmdRequestPollInterval_IMPL` (`0xde0002`).
    pub fn request_poll_interval(
        &mut self,
        client: u32,
        handle: u32,
        interval_ms: u32,
        send: impl FnMut(u32, PollRequest) -> NvStatus,
    ) -> NvStatus {
        let Some(slot) = self.object_slot(client, handle) else {
            return status::INVALID_STATE;
        };
        let Some(o) = self.objects.as_slice()[slot] else {
            return status::INVALID_STATE;
        };
        let Some(b) = self.buffer(o.gpu) else {
            return status::NOT_SUPPORTED;
        };
        // 0 resets the object to the default; below the minimum is refused
        if interval_ms < poll_interval_min_ms() && interval_ms != 0 {
            return status::INVALID_ARGUMENT;
        }
        // longer than the default is satisfied by the default
        let input = if interval_ms > b.default_interval_ms || interval_ms == 0 {
            b.default_interval_ms
        } else {
            interval_ms
        };
        let client_original = o.interval_ms;
        self.set_object_interval(slot, input);
        // the minimum over all objects and the union of their masks: with GSP-RM's state confirmed this is the
        // stock request (a shorter interval is sent with `lastPolledDataMask`, which is then the union; otherwise
        // `send_rpc` sends nothing when nothing changes), and it repairs a state a failed cleanup left behind
        let st = self.helper(o.gpu, send);
        if st != status::OK {
            self.set_object_interval(slot, client_original);
        }
        st
    }

    fn set_object_interval(&mut self, slot: usize, interval_ms: u32) {
        if let Some(o) = self.objects.as_mut_slice()[slot].as_mut() {
            o.interval_ms = interval_ms;
        }
    }

    /// The poll update the destructors of freed objects ask for (`_handlePollMaskHelper(pGpu, FALSE, TRUE)`, errors
    /// only logged), once per GPU an object left.
    /// A failed update stays pending for the GPU (up to [`RECONCILE_RETRIES`] in a row): the objects' owners have
    /// let go of them, so no later request of theirs would repair GSP-RM's poll state.
    pub fn reconcile(&mut self, mut send: impl FnMut(u32, PollRequest) -> NvStatus) {
        for i in 0..self.buffers.len() {
            let gpu = match self.buffers.as_mut_slice()[i].as_mut() {
                Some(b) if b.dirty => {
                    b.dirty = false;
                    b.gpu
                }
                _ => continue,
            };
            let st = self.helper(gpu, &mut send);
            if let Some(b) = self.buffers.as_mut_slice()[i].as_mut() {
                if st == status::OK {
                    b.reconcile_failures = 0;
                } else {
                    b.reconcile_failures = b.reconcile_failures.saturating_add(1);
                    b.dirty = b.reconcile_failures < RECONCILE_RETRIES;
                }
            }
        }
    }

    /// The shadow buffers some `0xde` object maps, which [`refresh_shadow`] keeps current.
    pub fn mapped_shadows(&self) -> impl Iterator<Item = Buffer> + '_ {
        self.buffers
            .iter()
            .flatten()
            .filter(|b| b.shadow && self.objects.iter().flatten().any(|o| o.gpu == b.gpu))
            .copied()
    }

    /// Whether [`Self::reconcile`] has work.
    pub fn needs_reconcile(&self) -> bool {
        self.buffers.iter().flatten().any(|b| b.dirty)
    }

    /// `_handlePollMaskHelper` without a permanent mask: the union of the objects' masks and the minimum of their
    /// intervals, starting from the default (`_gpushareddataGetPollDataUnion`).
    fn helper(&mut self, gpu: u32, mut send: impl FnMut(u32, PollRequest) -> NvStatus) -> NvStatus {
        let Some(b) = self.buffer(gpu) else {
            return status::NOT_SUPPORTED;
        };
        let mut req = PollRequest {
            mask: b.kernel_mask,
            interval_ms: b.default_interval_ms,
        };
        for o in self.objects.iter().flatten().filter(|o| o.gpu == gpu) {
            req.mask |= o.mask;
            req.interval_ms = req.interval_ms.min(o.interval_ms);
        }
        let st = self.send_rpc(gpu, req, &mut send);
        if st == status::OK {
            // GSP-RM holds the live aggregate: a later failed cleanup starts with a fresh retry budget
            if let Some(b) = self.buffer_mut(gpu) {
                b.reconcile_failures = 0;
            }
        }
        st
    }

    /// `_gpushareddataSendDataPollRpc`: nothing to send when GSP-RM already polls exactly this; the global state
    /// follows only an accepted request.
    fn send_rpc(
        &mut self,
        gpu: u32,
        req: PollRequest,
        send: &mut impl FnMut(u32, PollRequest) -> NvStatus,
    ) -> NvStatus {
        if req.interval_ms == 0 {
            return status::INVALID_ARGUMENT;
        }
        let Some(b) = self.buffer(gpu) else {
            return status::NOT_SUPPORTED;
        };
        if req.mask == b.last_mask && req.interval_ms == b.interval_ms && !b.unconfirmed {
            return status::OK;
        }
        let st = send(gpu, req);
        if st != status::OK {
            if st == UNCONFIRMED {
                // GSP-RM may poll what was asked although the caller undoes it (a failed allocation drops its
                // object, a failed control keeps the old mask): the GPU owes GSP-RM an update
                if let Some(b) = self.buffer_mut(gpu) {
                    b.unconfirmed = true;
                    b.dirty = true;
                }
            }
            return st;
        }
        if let Some(b) = self.buffer_mut(gpu) {
            b.last_mask = req.mask;
            b.interval_ms = req.interval_ms;
            b.unconfirmed = false;
        }
        status::OK
    }
}

#[cfg(test)]
#[path = "rusd_tests.rs"]
mod tests;
