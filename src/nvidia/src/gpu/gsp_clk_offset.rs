//! GSP-RM 580 programmable clock-domain VF offset parsing and patching.
//!
//! Matches NVML's live `nvmlDeviceSetGpcClkVfOffset` / `nvmlDeviceSetMemClkVfOffset`
//! sequence observed on Ada (`AD107`) GSP-RM 580.196.07:
//! - `0x2080_9029` (`NV2080_CTRL_CMD_CLK_CLK_DOMAINS_GET_INFO`, 904 B):
//!   - `+0x00`: `objMask: u32`
//!   - `+0x04`: `progMask: u32` (bitmask of programmable domains)
//!   - `+0x08 + i * 28` (`i in 0..32`): per-domain descriptor
//!     - `+0x04`: `domain: u32` (`0x01` = GPCCLK, `0x10` = MCLK)
//!     - `+0x10`: `freq_delta_max_khz: i32`
//!     - `+0x14`: `freq_delta_min_khz: i32`
//! - `0x2080_9030` (`NV2080_CTRL_CMD_CLK_CLK_DOMAINS_GET_CONTROL`, 1544 B) /
//!   `0x2080_d031` (`NV2080_CTRL_CMD_CLK_CLK_DOMAINS_SET_CONTROL`, 1544 B):
//!   - `+0x00`: `objMask: u32`, `+0x04`: `progMask: u32`
//!   - `+0x08 + i * 48`: per-domain control record
//!     - `+0x08`: `delta_khz: i32` (signed real clock offset in kHz)

use crate::le::{get, set};

pub const CMD_CLK_DOMAINS_GET_INFO: u32 = 0x2080_9029;
pub const CMD_CLK_DOMAINS_GET_CONTROL: u32 = 0x2080_9030;
pub const CMD_CLK_DOMAINS_SET_CONTROL: u32 = 0x2080_d031;

pub const GET_INFO_BYTES: usize = 904;
pub const GET_INFO_BYTES_R620: usize = 908;
pub const CONTROL_BYTES: usize = 1544;

const HEADER_BYTES: usize = 8;
const HEADER_BYTES_R620: usize = 12;
const MAX_DOMAINS: usize = 32;
const INFO_STRIDE: usize = 28;
const CTRL_STRIDE: usize = 48;

pub const CLK_DOMAIN_GPCCLK: u32 = 0x0000_0001;
pub const CLK_DOMAIN_MCLK: u32 = 0x0000_0010;

/// Domain selection bits for masked clock-offset patching.
pub const DOMAIN_MASK_GPC: u32 = 1 << 0;
pub const DOMAIN_MASK_MEM: u32 = 1 << 1;
pub const DOMAIN_MASK_BOTH: u32 = DOMAIN_MASK_GPC | DOMAIN_MASK_MEM;

/// One programmable clock domain entry extracted from `0x2080_9029`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DomainRange {
    pub index: u8,
    pub min_khz: i32,
    pub max_khz: i32,
}

impl DomainRange {
    /// Clamps `target_khz` to the VBIOS-advertised `[min_khz, max_khz]` range.
    #[inline]
    pub fn clamp_khz(self, target_khz: i64) -> i32 {
        let lo = i64::from(self.min_khz);
        let hi = i64::from(self.max_khz);
        if lo > hi {
            return 0;
        }
        target_khz.clamp(lo, hi) as i32
    }
}

/// Discovered programmable `GPCCLK` and `MCLK` slots from `0x2080_9029`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProgDomains {
    pub prog_mask: u32,
    pub gpc: Option<DomainRange>,
    pub mclk: Option<DomainRange>,
}

/// Result of patching a `0x2080_9030` control buffer for `0x2080_d031`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AppliedOffsets {
    pub gpc_khz: i32,
    pub mclk_khz: i32,
    /// Bit 0 = GPCCLK patched, bit 1 = MCLK patched.
    pub patched_mask: u32,
}

/// Extended patch outcome including previous hardware deltas (for rollback) and
/// any requested domain whose programmable bit was absent from `0x2080_9029`/`0x2080_9030`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MaskedPatch {
    pub applied: AppliedOffsets,
    pub prev_gpc_khz: i32,
    pub prev_mclk_khz: i32,
    /// Bit 0 = GPCCLK requested in `domain_mask` but unprogrammable/missing, bit 1 = MCLK.
    pub missing_mask: u32,
}

/// Parses `0x2080_9029` (`GET_INFO`, 904 B on R580) and returns programmable GPCCLK/MCLK ranges.
#[inline(never)]
pub fn parse_prog_domains(info: &[u8]) -> Option<ProgDomains> {
    parse_prog_domains_with_header(info, GET_INFO_BYTES, HEADER_BYTES)
}

/// Parses R620 `0x2080_9029` (`GET_INFO`, 908 B: 12-byte header before `domains[32]`) and returns
/// programmable GPCCLK/MCLK ranges.
#[inline(never)]
pub fn parse_prog_domains_r620(info: &[u8]) -> Option<ProgDomains> {
    parse_prog_domains_with_header(info, GET_INFO_BYTES_R620, HEADER_BYTES_R620)
}

#[inline(never)]
fn parse_prog_domains_with_header(
    info: &[u8],
    min_bytes: usize,
    header_bytes: usize,
) -> Option<ProgDomains> {
    if info.len() < min_bytes {
        return None;
    }
    let obj_mask = get::u32(info, 0)?;
    let prog_mask = get::u32(info, 4)? & obj_mask;
    let mut out = ProgDomains {
        prog_mask,
        gpc: None,
        mclk: None,
    };
    let mut i = 0usize;
    while i < MAX_DOMAINS {
        if (prog_mask & (1u32 << i)) != 0 {
            let base = header_bytes + i * INFO_STRIDE;
            let domain = get::u32(info, base + 0x04)?;
            let max_khz = get::u32(info, base + 0x10)? as i32;
            let min_khz = get::u32(info, base + 0x14)? as i32;
            if min_khz <= max_khz {
                let range = DomainRange {
                    index: i as u8,
                    min_khz,
                    max_khz,
                };
                if domain == CLK_DOMAIN_GPCCLK && out.gpc.is_none() {
                    out.gpc = Some(range);
                } else if domain == CLK_DOMAIN_MCLK && out.mclk.is_none() {
                    out.mclk = Some(range);
                }
            }
        }
        i += 1;
    }
    Some(out)
}

/// Prepares a `0x2080_9030` (`GET_CONTROL`, 1544 B) request buffer with the
/// `progMask` from `0x2080_9029` at offset `+0x04` (required input for GSP-RM).
#[inline(never)]
pub fn prepare_get_control(domains: &ProgDomains, control: &mut [u8]) {
    crate::le::idx::zero(control);
    set::u32(control, 4, domains.prog_mask);
}

/// Patches a `0x2080_9030` (`GET_CONTROL`, 1544 B) reply buffer in place for `0x2080_d031`.
///
/// - `gpc_offset_mhz`: core offset in MHz (`1 MHz = 1000 kHz`).
/// - `mem_offset_mhz`: effective memory offset in MHz matching NVML
///   `nvmlDeviceSetMemClkVfOffset` (`1 MHz effective = 500 kHz` real MCLK).
///
/// A zero offset leaves that domain untouched (used on boot when stock offsets are requested).
/// Non-zero offsets are clamped to the VBIOS `[min_khz, max_khz]` range discovered from
/// `0x2080_9029`.
#[inline(never)]
pub fn patch_control_offsets(
    domains: &ProgDomains,
    control: &mut [u8],
    gpc_offset_mhz: i32,
    mem_offset_mhz: i32,
) -> AppliedOffsets {
    patch_control_offsets_with_zero(domains, control, gpc_offset_mhz, mem_offset_mhz, false)
}

/// Patches a `0x2080_9030` (`GET_CONTROL`, 1544 B) reply buffer in place for `0x2080_d031`,
/// optionally allowing explicit `0` resets when `allow_zero` is `true` (runtime sysfs updates).
///
/// When `allow_zero` is `true`, a domain is only marked in `patched_mask` if its target clamped
/// offset differs from the current delta already present in `control`, preventing redundant RPCs.
#[inline(never)]
pub fn patch_control_offsets_with_zero(
    domains: &ProgDomains,
    control: &mut [u8],
    gpc_offset_mhz: i32,
    mem_offset_mhz: i32,
    allow_zero: bool,
) -> AppliedOffsets {
    patch_control_offsets_khz_masked(
        domains,
        control,
        i64::from(gpc_offset_mhz).saturating_mul(1000),
        i64::from(mem_offset_mhz).saturating_mul(500),
        allow_zero,
        DOMAIN_MASK_BOTH,
    )
    .applied
}

/// Patches only the domains selected by `domain_mask` (`DOMAIN_MASK_GPC` / `DOMAIN_MASK_MEM`)
/// using target real deltas in kHz, preserving untouched domains and recording the previous
/// hardware kHz delta (for multi-GPU rollback) plus any requested domain missing its
/// programmable bit in `domains` or `control`.
#[inline(never)]
pub fn patch_control_offsets_khz_masked(
    domains: &ProgDomains,
    control: &mut [u8],
    gpc_target_khz: i64,
    mclk_target_khz: i64,
    allow_zero: bool,
    domain_mask: u32,
) -> MaskedPatch {
    let mut out = MaskedPatch::default();
    if control.len() < CONTROL_BYTES {
        out.missing_mask = domain_mask & DOMAIN_MASK_BOTH;
        return out;
    }
    let obj_mask = get::u32(control, 0).unwrap_or(0);
    let prog_mask = get::u32(control, 4).unwrap_or(0) & obj_mask;
    if (domain_mask & DOMAIN_MASK_GPC) != 0 && (allow_zero || gpc_target_khz != 0) {
        let mut ok = false;
        if let Some(gpc) = domains.gpc {
            let idx = usize::from(gpc.index);
            if idx < MAX_DOMAINS && (prog_mask & (1u32 << idx)) != 0 {
                ok = true;
                let khz = gpc.clamp_khz(gpc_target_khz);
                let off = HEADER_BYTES + idx * CTRL_STRIDE + 0x08;
                let cur = get::u32(control, off).unwrap_or(0) as i32;
                out.prev_gpc_khz = cur;
                if (allow_zero && cur != khz) || (!allow_zero && khz != 0) {
                    set::u32(control, off, khz as u32);
                    out.applied.gpc_khz = khz;
                    out.applied.patched_mask |= DOMAIN_MASK_GPC;
                }
            }
        }
        if !ok {
            out.missing_mask |= DOMAIN_MASK_GPC;
        }
    }
    if (domain_mask & DOMAIN_MASK_MEM) != 0 && (allow_zero || mclk_target_khz != 0) {
        let mut ok = false;
        if let Some(mclk) = domains.mclk {
            let idx = usize::from(mclk.index);
            if idx < MAX_DOMAINS && (prog_mask & (1u32 << idx)) != 0 {
                ok = true;
                let khz = mclk.clamp_khz(mclk_target_khz);
                let off = HEADER_BYTES + idx * CTRL_STRIDE + 0x08;
                let cur = get::u32(control, off).unwrap_or(0) as i32;
                out.prev_mclk_khz = cur;
                if (allow_zero && cur != khz) || (!allow_zero && khz != 0) {
                    set::u32(control, off, khz as u32);
                    out.applied.mclk_khz = khz;
                    out.applied.patched_mask |= DOMAIN_MASK_MEM;
                }
            }
        }
        if !ok {
            out.missing_mask |= DOMAIN_MASK_MEM;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rtx4060_info_fixture() -> [u8; GET_INFO_BYTES] {
        let mut buf = [0u8; GET_INFO_BYTES];
        // Observed RTX 4060 (AD107) 0x2080_9029 reply
        set::u32(&mut buf, 0x00, 0x0000_00ff);
        set::u32(&mut buf, 0x04, 0x0000_0003);
        // Domain 0: GPCCLK [-1000 MHz, +1000 MHz]
        set::u32(&mut buf, 0x08, 0x0000_0101);
        set::u32(&mut buf, 0x0c, CLK_DOMAIN_GPCCLK);
        set::u32(&mut buf, 0x10, 0x0000_0001);
        set::u32(&mut buf, 0x18, 1_000_000u32);
        set::u32(&mut buf, 0x1c, (-1_000_000i32) as u32);
        // Domain 1: MCLK [-1000 MHz real, +3000 MHz real] ([-2000, +6000] effective)
        set::u32(&mut buf, 0x24, 0x0000_0101);
        set::u32(&mut buf, 0x28, CLK_DOMAIN_MCLK);
        set::u32(&mut buf, 0x2c, 0x0000_0004);
        set::u32(&mut buf, 0x34, 3_000_000u32);
        set::u32(&mut buf, 0x38, (-1_000_000i32) as u32);
        buf
    }

    fn rtx4060_ctrl_fixture() -> [u8; CONTROL_BYTES] {
        let mut buf = [0u8; CONTROL_BYTES];
        set::u32(&mut buf, 0x00, 0x0000_00ff);
        set::u32(&mut buf, 0x04, 0x0000_0003);
        set::u32(&mut buf, 0x08, 0x0000_0101);
        set::u32(&mut buf, 0x38, 0x0000_0101);
        buf
    }

    #[test]
    fn parses_rtx4060_domains_and_patches_exact_nvml_offsets() {
        let info = rtx4060_info_fixture();
        let domains = parse_prog_domains(&info).expect("valid 904-byte info");
        assert_eq!(
            domains.gpc,
            Some(DomainRange {
                index: 0,
                min_khz: -1_000_000,
                max_khz: 1_000_000,
            })
        );
        assert_eq!(
            domains.mclk,
            Some(DomainRange {
                index: 1,
                min_khz: -1_000_000,
                max_khz: 3_000_000,
            })
        );

        assert_eq!(domains.prog_mask, 0x0000_0003);
        let mut req = [0xffu8; CONTROL_BYTES];
        prepare_get_control(&domains, &mut req);
        assert_eq!(get::u32(&req, 0), Some(0));
        assert_eq!(get::u32(&req, 4), Some(0x0000_0003));
        assert_eq!(get::u32(&req, 8), Some(0));

        let mut ctrl = rtx4060_ctrl_fixture();
        let applied = patch_control_offsets(&domains, &mut ctrl, 150, 500);
        assert_eq!(applied.gpc_khz, 150_000);
        assert_eq!(applied.mclk_khz, 250_000);
        assert_eq!(applied.patched_mask, 3);
        // Must match exact observed NVML diff offsets: 0x0010 and 0x0040.
        assert_eq!(get::u32(&ctrl, 0x0010), Some(150_000));
        assert_eq!(get::u32(&ctrl, 0x0040), Some(250_000));

        // Runtime reset back to (0, 0) with allow_zero=true zeroes both domains.
        let reset = patch_control_offsets_with_zero(&domains, &mut ctrl, 0, 0, true);
        assert_eq!(reset.gpc_khz, 0);
        assert_eq!(reset.mclk_khz, 0);
        assert_eq!(reset.patched_mask, 3);
        assert_eq!(get::u32(&ctrl, 0x0010), Some(0));
        assert_eq!(get::u32(&ctrl, 0x0040), Some(0));

        // Second idempotent (0, 0) call sees no delta and skips redundant RPCs.
        let noop = patch_control_offsets_with_zero(&domains, &mut ctrl, 0, 0, true);
        assert_eq!(noop.patched_mask, 0);
    }

    #[test]
    fn clamps_extreme_and_negative_offsets_to_vbios_bounds() {
        let info = rtx4060_info_fixture();
        let domains = parse_prog_domains(&info).unwrap();
        assert_eq!(domains.prog_mask, 0x0000_0003);
        let mut req = [0xffu8; CONTROL_BYTES];
        prepare_get_control(&domains, &mut req);
        assert_eq!(get::u32(&req, 0), Some(0));
        assert_eq!(get::u32(&req, 4), Some(0x0000_0003));
        assert_eq!(get::u32(&req, 8), Some(0));

        let mut ctrl = rtx4060_ctrl_fixture();
        let applied = patch_control_offsets(&domains, &mut ctrl, 5000, -9000);
        assert_eq!(applied.gpc_khz, 1_000_000);
        assert_eq!(applied.mclk_khz, -1_000_000);
        assert_eq!(applied.patched_mask, 3);
        assert_eq!(get::u32(&ctrl, 0x0010), Some(1_000_000));
        assert_eq!(get::u32(&ctrl, 0x0040), Some((-1_000_000i32) as u32));
    }

    #[test]
    fn rejects_short_buffers_and_noop_zero_offsets() {
        assert!(parse_prog_domains(&[0u8; 64]).is_none());
        let info = rtx4060_info_fixture();
        let domains = parse_prog_domains(&info).unwrap();
        assert_eq!(domains.prog_mask, 0x0000_0003);
        let mut req = [0xffu8; CONTROL_BYTES];
        prepare_get_control(&domains, &mut req);
        assert_eq!(get::u32(&req, 0), Some(0));
        assert_eq!(get::u32(&req, 4), Some(0x0000_0003));
        assert_eq!(get::u32(&req, 8), Some(0));

        let mut ctrl = rtx4060_ctrl_fixture();
        let applied = patch_control_offsets(&domains, &mut ctrl, 0, 0);
        assert_eq!(applied, AppliedOffsets::default());
        assert_eq!(get::u32(&ctrl, 0x0010), Some(0));
        assert_eq!(get::u32(&ctrl, 0x0040), Some(0));
    }

    #[test]
    fn parses_rtx5070ti_r620_domains_and_patches_offsets() {
        // Observed RTX 5070 Ti (GB203) 620.85.02 0x2080_9029 reply (908 B, 12-byte header).
        let mut info = [0u8; GET_INFO_BYTES_R620];
        set::u32(&mut info, 0x00, 0x0000_00ff);
        set::u32(&mut info, 0x04, 0x0000_0003);
        set::u32(&mut info, 0x08, 0x0000_0001);
        // Domain 0 @ +0x0c: GPCCLK [-1000 MHz, +1000 MHz]
        set::u32(&mut info, 0x0c, 0x0000_0101);
        set::u32(&mut info, 0x10, CLK_DOMAIN_GPCCLK);
        set::u32(&mut info, 0x1c, 1_000_000u32);
        set::u32(&mut info, 0x20, (-1_000_000i32) as u32);
        // Domain 1 @ +0x28: MCLK [-1000 MHz real, +3000 MHz real]
        set::u32(&mut info, 0x28, 0x0000_0101);
        set::u32(&mut info, 0x2c, CLK_DOMAIN_MCLK);
        set::u32(&mut info, 0x38, 3_000_000u32);
        set::u32(&mut info, 0x3c, (-1_000_000i32) as u32);

        assert!(parse_prog_domains_r620(&info[..GET_INFO_BYTES]).is_none());
        let domains = parse_prog_domains_r620(&info).expect("valid 908-byte R620 info");
        assert_eq!(
            domains.gpc,
            Some(DomainRange {
                index: 0,
                min_khz: -1_000_000,
                max_khz: 1_000_000,
            })
        );
        assert_eq!(
            domains.mclk,
            Some(DomainRange {
                index: 1,
                min_khz: -1_000_000,
                max_khz: 3_000_000,
            })
        );
        let mut ctrl = rtx4060_ctrl_fixture();
        let applied = patch_control_offsets_with_zero(&domains, &mut ctrl, 120, 1000, true);
        assert_eq!(applied.gpc_khz, 120_000);
        assert_eq!(applied.mclk_khz, 500_000);
        assert_eq!(applied.patched_mask, 3);
    }

    #[test]
    fn masked_patch_preserves_other_domain_and_reports_missing_prog_bit() {
        let domains = parse_prog_domains(&rtx4060_info_fixture()).unwrap();
        let mut ctrl = rtx4060_ctrl_fixture();
        // Seed live hardware offsets (e.g. set by NVML): GPC=+100 MHz, MCLK=+500 MHz real.
        set::u32(&mut ctrl, 0x0010, 100_000u32);
        set::u32(&mut ctrl, 0x0040, 500_000u32);

        // Writing GPCCLK alone to 0 must NOT clobber MCLK and must capture prev_gpc_khz for rollback.
        let p = patch_control_offsets_khz_masked(&domains, &mut ctrl, 0, 0, true, DOMAIN_MASK_GPC);
        assert_eq!(p.missing_mask, 0);
        assert_eq!(p.prev_gpc_khz, 100_000);
        assert_eq!(p.applied.patched_mask, DOMAIN_MASK_GPC);
        assert_eq!(get::u32(&ctrl, 0x0010), Some(0));
        assert_eq!(get::u32(&ctrl, 0x0040), Some(500_000));

        // Clear MCLK programmable bit in GET_CONTROL -> writing MCLK must report missing_mask.
        set::u32(&mut ctrl, 0x04, 0x0000_0001);
        let p2 = patch_control_offsets_khz_masked(
            &domains,
            &mut ctrl,
            0,
            250_000,
            true,
            DOMAIN_MASK_MEM,
        );
        assert_eq!(p2.missing_mask, DOMAIN_MASK_MEM);
        assert_eq!(p2.applied.patched_mask, 0);
    }
}
