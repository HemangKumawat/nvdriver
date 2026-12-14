//! Pure `no_std` 580.178.04 GSP-RM telemetry codec for Linux `/sys/class/hwmon`.
//!
//! Encodes request payloads and decodes live replies for both:
//! 1. Active TTL-cached GSP-RM polling from `hwmon_adapter.c` (making `/sys/class/hwmon`
//!    standalone for `lm-sensors` / `btop` / `nvtop` without any NVML daemon running).
//! 2. Zero-extra-RPC reply mirroring when an NVML client already queries these controls
//!    through `gsp_route.rs`.

/// `NV2080_CTRL_CMD_THERMAL_CHANNEL_GET_INFO` (1456 B).
pub const CMD_THERMAL_CHANNEL_GET_INFO: u32 = 0x2080_853a;
pub const LEN_THERMAL_CHANNEL_GET_INFO: usize = 1456;

/// `NV2080_CTRL_CMD_THERMAL_CHANNEL_GET_STATUS` (1832 B).
pub const CMD_THERMAL_CHANNEL_GET_STATUS: u32 = 0x2080_853b;
pub const LEN_THERMAL_CHANNEL_GET_STATUS: usize = 1832;

/// `NV2080_CTRL_CMD_THERMAL_EVENT_TEMP` (24 B).
pub const CMD_THERMAL_EVENT_TEMP: u32 = 0x2080_8546;
pub const LEN_THERMAL_EVENT_TEMP: usize = 24;
pub const THERMAL_EVENT_SLOWDOWN: u8 = 0x0d;
pub const THERMAL_EVENT_SHUTDOWN: u8 = 0x16;

/// `NV2080_CTRL_CMD_THERMAL_POLICY_GET_INFO` (1784 B). Ada GSP-RM answers `0x2080_8546`
/// with `NV_ERR_NOT_SUPPORTED`; libnvidia-ml then derives the limits from this policy pair.
pub const CMD_THERMAL_POLICY_GET_INFO: u32 = 0x2080_852a;
pub const LEN_THERMAL_POLICY_GET_INFO: usize = 1784;

/// `NV2080_CTRL_CMD_THERMAL_POLICY_GET_STATUS` (3324 B in R620).
pub const CMD_THERMAL_POLICY_GET_STATUS: u32 = 0x2080_852b;
pub const LEN_THERMAL_POLICY_GET_STATUS_R620: usize = 3324;

/// `NV2080_CTRL_CMD_THERMAL_POLICY_GET_CONTROL` (1440 B).
pub const CMD_THERMAL_POLICY_GET_CONTROL: u32 = 0x2080_852c;
pub const LEN_THERMAL_POLICY_GET_CONTROL: usize = 1440;

/// `NV2080_CTRL_CMD_FAN_COOLER_GET_INFO` (1432 B) & `GET_STATUS` (844 B in R620).
pub const CMD_FAN_COOLER_GET_INFO: u32 = 0x2080_852e;
pub const LEN_FAN_COOLER_GET_INFO_R620: usize = 1432;
pub const CMD_FAN_COOLER_GET_STATUS: u32 = 0x2080_852f;
pub const LEN_FAN_COOLER_GET_STATUS_R620: usize = 844;

/// `NV2080_CTRL_CMD_PMGR_PWR_MONITOR_GET_INFO` (11680 B in R580, 54352 B in R620).
pub const CMD_PMGR_PWR_MONITOR_GET_INFO: u32 = 0x2080_a612;
pub const LEN_PMGR_PWR_MONITOR_GET_INFO: usize = 11680;
pub const LEN_PMGR_PWR_MONITOR_GET_INFO_R620: usize = 54_352;

/// `NV2080_CTRL_CMD_PMGR_PWR_MONITOR_GET_STATUS` (16916 B in R580, 79936 B in R620).
pub const CMD_PMGR_PWR_MONITOR_GET_STATUS: u32 = 0x2080_a613;
pub const LEN_PMGR_PWR_MONITOR_GET_STATUS: usize = 16916;
pub const LEN_PMGR_PWR_MONITOR_GET_STATUS_R620: usize = 79_936;

/// R620 die floorplan & FB info controls (standard public SDK structs).
pub const CMD_GR_GET_PHYS_GPC_MASK: u32 = 0x2080_1232;
pub const LEN_GR_GET_PHYS_GPC_MASK: usize = 8;
pub const CMD_GR_GET_TPC_MASK: u32 = 0x2080_122b;
pub const LEN_GR_GET_TPC_MASK: usize = 24;
pub const CMD_GR_GET_ROP_INFO: u32 = 0x2080_1213;
pub const LEN_GR_GET_ROP_INFO: usize = 12;
pub const CMD_FB_GET_INFO_V2: u32 = 0x2080_1303;
pub const LEN_FB_GET_INFO_V2: usize = 1028;

/// `NV2080_CTRL_CMD_PMGR_PWR_POLICY_GET_INFO` (8620 B).
pub const CMD_PMGR_PWR_POLICY_GET_INFO: u32 = 0x2080_a618;
pub const LEN_PMGR_PWR_POLICY_GET_INFO: usize = 8620;

/// `NV2080_CTRL_CMD_PMGR_PWR_POLICY_IDX_LIMIT_ARB_OUTPUT_GET` (8 B).
pub const CMD_PMGR_PWR_POLICY_LIMIT_GET: u32 = 0x2080_a61f;
pub const LEN_PMGR_PWR_POLICY_LIMIT_GET: usize = 8;

/// `NV2080_CTRL_CMD_CLK_GET_INFO_V2` (1544 B).
pub const CMD_CLK_GET_INFO_V2: u32 = 0x2080_9004;
pub const LEN_CLK_GET_INFO_V2: usize = 1544;
pub const CLK_DOMAIN_GPCCLK: u32 = 0x0000_0001;
pub const CLK_DOMAIN_MCLK: u32 = 0x0000_0010;

/// `NV2080_CTRL_CMD_PERF_GET_UTILIZATION_V2` (1168 B).
pub const CMD_PERF_GET_UTILIZATION_V2: u32 = 0x2080_a097;
pub const LEN_PERF_GET_UTILIZATION_V2: usize = 1168;
pub const UTIL_DOMAIN_GR: u32 = 0x0000_0001;
pub const UTIL_DOMAIN_FB: u32 = 0x0000_0010;

/// `NV2080_CTRL_CMD_PERF_GET_CURRENT_PSTATE` (4 B).
pub const CMD_PERF_GET_CURRENT_PSTATE: u32 = 0x2080_2068;
pub const LEN_PERF_GET_CURRENT_PSTATE: usize = 4;

/// `NV2080_CTRL_CMD_VOLT_RAILS_GET_INFO` (2188 B).
pub const CMD_VOLT_RAILS_GET_INFO: u32 = 0x2080_b201;
pub const LEN_VOLT_RAILS_GET_INFO: usize = 2188;

/// `NV2080_CTRL_CMD_VOLT_RAILS_GET_STATUS` (3232 B).
pub const CMD_VOLT_RAILS_GET_STATUS: u32 = 0x2080_b202;
pub const LEN_VOLT_RAILS_GET_STATUS: usize = 3232;
pub const VOLT_RAIL_DOMAIN_LOGIC: u8 = 1;

/// `HwmonSample::valid_mask` bits.
pub const VALID_TEMP: u32 = 1 << 0;
pub const VALID_TEMP_MAX: u32 = 1 << 1;
pub const VALID_TEMP_CRIT: u32 = 1 << 2;
pub const VALID_POWER: u32 = 1 << 3;
pub const VALID_POWER_CAP: u32 = 1 << 4;
pub const VALID_VOLT: u32 = 1 << 5;
pub const VALID_GPC_CLK: u32 = 1 << 6;
pub const VALID_MEM_CLK: u32 = 1 << 7;
pub const VALID_GPU_UTIL: u32 = 1 << 8;
pub const VALID_MEM_UTIL: u32 = 1 << 9;
pub const VALID_PSTATE: u32 = 1 << 10;

/// C-ABI telemetry snapshot shared between Rust GSP-RM polling and `hwmon_adapter.c`.
/// Must stay layout-identical to `struct nv_rs_hwmon_sample` in `hwmon_adapter.h`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HwmonSample {
    pub valid_mask: u32,
    pub temp_mc: i32,
    pub temp_max_mc: i32,
    pub temp_crit_mc: i32,
    pub power_uw: u64,
    pub power_cap_uw: u64,
    pub volt_mv: u32,
    pub gpc_mhz: u32,
    pub mem_mhz: u32,
    pub gpu_util_pct: u32,
    pub mem_util_pct: u32,
    pub pstate: u32,
}

impl HwmonSample {
    /// Builds a field-masked snapshot containing ONLY measurements that actually
    /// arrived from a live poll. Unavailable (`None`) fields keep their `valid_mask`
    /// bit cleared so `/sys/class/hwmon` returns `-ENODATA` instead of publishing
    /// cached fallback defaults (such as 30 C / 830 mV).
    pub fn from_optional_readings(
        temp_c: Option<u32>,
        power_mw: Option<u32>,
        gpc_khz: Option<u32>,
        mclk_khz: Option<u32>,
        gpu_util_pct: Option<u32>,
        mem_util_pct: Option<u32>,
    ) -> Self {
        let mut s = Self::default();
        if let Some(c) = temp_c {
            if c > 0 && c <= 150 {
                s.temp_mc = (c * 1000) as i32;
                s.valid_mask |= VALID_TEMP;
            }
        }
        if let Some(mw) = power_mw {
            if mw > 0 {
                s.power_uw = u64::from(mw) * 1000;
                s.valid_mask |= VALID_POWER;
            }
        }
        if let Some(khz) = gpc_khz {
            let mhz = khz / 1000;
            if mhz > 0 {
                s.gpc_mhz = mhz.min(i32::MAX as u32);
                s.valid_mask |= VALID_GPC_CLK;
            }
        }
        if let Some(khz) = mclk_khz {
            let mhz = khz / 1000;
            if mhz > 0 {
                s.mem_mhz = mhz.min(i32::MAX as u32);
                s.valid_mask |= VALID_MEM_CLK;
            }
        }
        if let Some(pct) = gpu_util_pct {
            s.gpu_util_pct = pct.min(100);
            s.valid_mask |= VALID_GPU_UTIL;
        }
        if let Some(pct) = mem_util_pct {
            s.mem_util_pct = pct.min(100);
            s.valid_mask |= VALID_MEM_UTIL;
        }
        s
    }
}

use crate::le::{get::u32 as rd32, set::u32 as wr32};

/// Converts NVIDIA S24.8 fixed-point Celsius to millidegrees Celsius in `i64`
/// so callers can validate range before narrowing to `i32`.
#[inline(always)]
pub fn fxp24_8_to_millic_i64(raw: i32) -> i64 {
    (i64::from(raw) * 1000) >> 8
}

/// Converts NVIDIA S24.8 fixed-point Celsius to millidegrees Celsius, saturating on overflow.
#[inline(always)]
pub fn fxp24_8_to_millic(raw: i32) -> i32 {
    fxp24_8_to_millic_i64(raw).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// Extracts the primary GPU thermal channel index from a `0x2080_853a` reply.
pub fn parse_thermal_channel_info(buf: &[u8]) -> Option<u8> {
    if buf.len() < 0x28 {
        return None;
    }
    let pri_gpu_avg = buf[0x24];
    if pri_gpu_avg < 32 {
        return Some(pri_gpu_avg);
    }
    let pri_gpu_max = buf[0x25];
    if pri_gpu_max < 32 {
        return Some(pri_gpu_max);
    }
    let mask = rd32(buf, 0x04)?;
    if mask != 0 {
        Some(mask.trailing_zeros() as u8)
    } else {
        None
    }
}

/// Encodes a `0x2080_853b` (`THERMAL_CHANNEL_GET_STATUS`) request for channel `ch`.
pub fn encode_thermal_channel_status_req(buf: &mut [u8], ch: u8) -> bool {
    if buf.len() < LEN_THERMAL_CHANNEL_GET_STATUS || ch >= 32 {
        return false;
    }
    wr32(buf, 0x00, 1);
    wr32(buf, 0x04, 1u32 << ch);
    true
}

/// Decodes GPU temperature in millidegrees Celsius from a `0x2080_853b` reply.
pub fn decode_thermal_channel_status(buf: &[u8], ch: Option<u8>) -> Option<i32> {
    if buf.len() < 0x28 + 0x38 {
        return None;
    }
    let mask = rd32(buf, 0x04)?;
    let idx = match ch {
        Some(c) => {
            if c < 32 && (mask == 0 || (mask & (1u32 << c)) != 0) {
                c as usize
            } else {
                return None;
            }
        }
        None if mask != 0 => mask.trailing_zeros() as usize,
        None => return None,
    };
    let base = 0x28 + idx * 0x38;
    let raw = rd32(buf, base + 4)? as i32;
    let mc = fxp24_8_to_millic_i64(raw);
    if (-40_000..=150_000).contains(&mc) && mc != 0 {
        Some(mc as i32)
    } else {
        None
    }
}

/// Encodes a `0x2080_8546` (`THERMAL_EVENT_TEMP`) request for `event_id`.
pub fn encode_thermal_event_temp_req(buf: &mut [u8], event_id: u8) -> bool {
    if buf.len() < LEN_THERMAL_EVENT_TEMP {
        return false;
    }
    buf[0] = event_id;
    true
}

/// Decodes a thermal limit (m°C) from a `0x2080_8546` reply.
pub fn decode_thermal_event_temp(buf: &[u8]) -> Option<i32> {
    if buf.len() < 8 {
        return None;
    }
    let raw = rd32(buf, 0x04)? as i32;
    let mc = fxp24_8_to_millic_i64(raw);
    if (30_000..=150_000).contains(&mc) {
        Some(mc as i32)
    } else {
        None
    }
}

/// Extracts `(objMask, gpuMaxIdx)` from a `0x2080_852a` reply (libnvidia-ml `0xb6240`):
/// `objMask` at `+0x08`, `policyIdxs[3]` (GPU max operating temp policy) at `+0x13`.
pub fn parse_thermal_policy_info(buf: &[u8]) -> Option<(u32, u8)> {
    let mask = rd32(buf, 0x08)?;
    let idx = *buf.get(0x13)?;
    (mask != 0 && idx < 16 && mask & (1 << idx) != 0).then_some((mask, idx))
}

/// Encodes a `0x2080_852c` request: `objMask` at `+0x08` (libnvidia-ml `0xb70a4`).
pub fn encode_thermal_policy_control_req(buf: &mut [u8], mask: u32) -> bool {
    if buf.len() < LEN_THERMAL_POLICY_GET_CONTROL || mask == 0 {
        return false;
    }
    wr32(buf, 0x08, mask);
    true
}

/// Decodes `(slowdown_mc, shutdown_mc)` from a `0x2080_852c` reply (`0x2080_852a` supplied
/// `gpu_max_idx`). The GPU max operating temp is the S24.8 value at `0x24 + 88 * idx`; the
/// header holds two T.Limit offsets (`+0x18`, `+0x1c`, S24.8 C, `0xff00` = unset) relative to
/// it (`T.Limit = max_op - T`), so the absolute threshold is `max_op - offset`. The offsets are
/// not labelled in the header, so the lower threshold is slowdown and the higher is shutdown.
pub fn decode_thermal_policy_limits(buf: &[u8], gpu_max_idx: u8) -> Option<(i32, i32)> {
    let max_mc = fxp24_8_to_millic_i64(rd32(buf, 0x24 + 88 * usize::from(gpu_max_idx))? as i32);
    if !(30_000..=150_000).contains(&max_mc) {
        return None;
    }
    let abs = |off: usize| -> Option<i64> {
        let raw = rd32(buf, off)? as i32;
        (raw != 0xff00).then_some(max_mc - fxp24_8_to_millic_i64(raw))
    };
    let (a, b) = (abs(0x18)?, abs(0x1c)?);
    let (lo, hi) = (a.min(b), a.max(b));
    ((30_000..=150_000).contains(&lo) && hi <= 150_000 && lo != hi)
        .then_some((lo as i32, hi as i32))
}

/// Extracts the power monitor channel mask from a `0x2080_a612` reply.
/// `NV2080_CTRL_PMGR_PWR_MONITOR_GET_INFO_PARAMS`: `channelMask` is at `+0x08`
/// (`super.objMask` after the 8-byte header).
pub fn parse_pwr_monitor_info(buf: &[u8]) -> Option<u32> {
    let mask8 = rd32(buf, 0x08).unwrap_or(0);
    if mask8 != 0 {
        return Some(mask8);
    }
    let mask4 = rd32(buf, 0x04).unwrap_or(0);
    (mask4 != 0).then_some(mask4)
}

/// Encodes a `0x2080_a613` (`PMGR_PWR_MONITOR_GET_STATUS`) request.
pub fn encode_pwr_monitor_status_req(buf: &mut [u8], channel_mask: u32) -> bool {
    if buf.len() < LEN_PMGR_PWR_MONITOR_GET_STATUS || channel_mask == 0 {
        return false;
    }
    wr32(buf, 0x00, 0xff);
    wr32(buf, 0x04, channel_mask);
    true
}

/// Decodes total GPU board power in microwatts from a `0x2080_a613` reply.
pub fn decode_pwr_monitor_status(buf: &[u8]) -> Option<u64> {
    let mw = rd32(buf, 0x08)?;
    if (1..=2_000_000).contains(&mw) {
        Some(u64::from(mw) * 1000)
    } else {
        None
    }
}

/// Selects the `0x2080_a61f` request index the way libnvidia-ml 580.178.04 does
/// (`nvmlDeviceGetPowerManagementLimit`, `0xfee25`): `1` when `policyIdxs[0]` (`+0x28`) is
/// present, else `8` when `policyIdxs[2]` (`+0x2a`) is present (`0xff` = absent). Both are the
/// literal request bytes the stock library sends, not table indices.
pub fn parse_pwr_policy_info(buf: &[u8]) -> Option<u8> {
    if buf.len() < 0x30 {
        return None;
    }
    if buf[0x28] != 0xff {
        Some(0x01)
    } else if buf[0x2a] != 0xff {
        Some(0x08)
    } else {
        None
    }
}

/// Encodes a `0x2080_a61f` (`PMGR_PWR_POLICY_IDX_LIMIT_ARB_OUTPUT_GET`) request.
pub fn encode_pwr_policy_limit_req(buf: &mut [u8], policy_idx: u8) -> bool {
    if buf.len() < LEN_PMGR_PWR_POLICY_LIMIT_GET || policy_idx >= 32 {
        return false;
    }
    buf[0] = policy_idx;
    true
}

/// Decodes active GPU power cap in microwatts from a `0x2080_a61f` reply.
pub fn decode_pwr_policy_limit(buf: &[u8]) -> Option<u64> {
    let mw = rd32(buf, 0x04)?;
    if (1_000..=2_000_000).contains(&mw) {
        Some(u64::from(mw) * 1000)
    } else {
        None
    }
}

/// Encodes a `0x2080_9004` (`CLK_GET_INFO_V2`) request for GPCCLK and MCLK.
pub fn encode_clk_get_info_v2_req(buf: &mut [u8]) -> bool {
    if buf.len() < LEN_CLK_GET_INFO_V2 {
        return false;
    }
    wr32(buf, 0x00, 0);
    wr32(buf, 0x04, 2);
    wr32(buf, 8 + 4, CLK_DOMAIN_GPCCLK);
    wr32(buf, 8 + 48 + 4, CLK_DOMAIN_MCLK);
    true
}

/// Decodes `(gpc_mhz, mem_mhz)` from a `0x2080_9004` reply (`None` if domain absent/zero).
pub fn decode_clk_get_info_v2(buf: &[u8]) -> (Option<u32>, Option<u32>) {
    let Some(count) = rd32(buf, 0x04) else {
        return (None, None);
    };
    let count = (count as usize).min(32);
    let mut gpc = None;
    let mut mem = None;
    for i in 0..count {
        let base = 8 + i * 48;
        if base + 12 > buf.len() {
            break;
        }
        let dom = rd32(buf, base + 4).unwrap_or(0);
        let khz = rd32(buf, base + 8).unwrap_or(0);
        if khz == 0 {
            continue;
        }
        let mhz = khz / 1000;
        if dom == CLK_DOMAIN_GPCCLK && mhz > 0 {
            gpc = Some(mhz);
        } else if dom == CLK_DOMAIN_MCLK && mhz > 0 {
            mem = Some(mhz);
        }
    }
    (gpc, mem)
}

/// Encodes a `0x2080_a097` (`PERF_GET_UTILIZATION_V2`) request for GR and FB utilization.
pub fn encode_perf_util_v2_req(buf: &mut [u8]) -> bool {
    if buf.len() < LEN_PERF_GET_UTILIZATION_V2 {
        return false;
    }
    wr32(buf, 0x00, 2);
    wr32(buf, 0x04, UTIL_DOMAIN_GR);
    wr32(buf, 0x14, UTIL_DOMAIN_FB);
    true
}

/// Decodes `(gpu_util_pct, mem_util_pct)` from a `0x2080_a097` reply.
///
/// Both `GP100` stock 580.178.04 and `AD106M` GSP-RM 580.178.04 return a populated
/// `samplingPeriodUs` (`+0x488`, e.g. `167_000` / `200_000`) with `bValid` (`+0x48c`) set
/// to `0`, while `nvdriver`'s native handler sets `+0x48c = 1`. Reject only when both
/// trailing words are zero (untouched request buffer).
pub fn decode_perf_util_v2(buf: &[u8]) -> (Option<u32>, Option<u32>) {
    if rd32(buf, 0x488).unwrap_or(0) == 0 && rd32(buf, 0x48c).unwrap_or(0) == 0 {
        return (None, None);
    }
    let Some(n) = rd32(buf, 0x00) else {
        return (None, None);
    };
    let n = (n as usize).min(32);
    let mut gpu = None;
    let mut mem = None;
    for i in 0..n {
        let base = 4 + i * 16;
        if base + 8 > buf.len() {
            break;
        }
        let dom = rd32(buf, base).unwrap_or(0);
        let pct = rd32(buf, base + 4).unwrap_or(0).min(100);
        if dom == UTIL_DOMAIN_GR {
            gpu = Some(pct);
        } else if dom == UTIL_DOMAIN_FB {
            mem = Some(pct);
        }
    }
    (gpu, mem)
}

/// Decodes current P-state index (`0..=15`) from a `0x2080_2068` bitmask reply.
pub fn decode_current_pstate(buf: &[u8]) -> Option<u32> {
    let mask = rd32(buf, 0x00)?;
    if mask == 0 {
        return None;
    }
    let idx = mask.trailing_zeros();
    (idx <= 15).then_some(idx)
}

/// Extracts `(rail_mask, primary_rail_idx)` from a `0x2080_b201` (`VOLT_RAILS_GET_INFO`) reply.
///
/// Prefers the first rail whose `voltDomain` (`+0x3f + idx * 0x44`) equals
/// [`VOLT_RAIL_DOMAIN_LOGIC`], falling back to the lowest set bit in `railMask` (`+0x04`).
pub fn parse_volt_rails_info(buf: &[u8]) -> Option<(u32, u8)> {
    if buf.len() < LEN_VOLT_RAILS_GET_INFO {
        return None;
    }
    let mask = rd32(buf, 0x04)?;
    if mask == 0 {
        return None;
    }
    for idx in 0..32usize {
        if (mask & (1u32 << idx)) != 0 && buf[0x3f + idx * 0x44] == VOLT_RAIL_DOMAIN_LOGIC {
            return Some((mask, idx as u8));
        }
    }
    Some((mask, mask.trailing_zeros() as u8))
}

/// Encodes a `0x2080_b202` (`VOLT_RAILS_GET_STATUS`) request for `rail_mask`.
pub fn encode_volt_rails_status_req(buf: &mut [u8], rail_mask: u32) -> bool {
    if buf.len() < LEN_VOLT_RAILS_GET_STATUS || rail_mask == 0 {
        return false;
    }
    wr32(buf, 0x00, 0xff);
    wr32(buf, 0x04, rail_mask);
    true
}

/// Decodes GPU core voltage in millivolts from a `0x2080_b202` reply.
pub fn decode_volt_rails_status_mv(buf: &[u8], rail_idx: Option<u8>) -> Option<u32> {
    if buf.len() < LEN_VOLT_RAILS_GET_STATUS {
        return None;
    }
    let mask = rd32(buf, 0x04).unwrap_or(0);
    let idx = match rail_idx {
        Some(c) => {
            if c < 32 && (mask == 0 || (mask & (1u32 << c)) != 0) {
                c as usize
            } else {
                return None;
            }
        }
        None if mask != 0 => mask.trailing_zeros() as usize,
        None => return None,
    };
    let uv = rd32(buf, 0x24 + idx * 0x64)?;
    if (100_000..=2_500_000).contains(&uv) {
        Some(uv / 1000)
    } else {
        None
    }
}

/// Zero-extra-RPC reply sniffer: extracts any hwmon telemetry from a successful GSP-RM
/// `RM_CONTROL` reply already issued by an NVML/CUDA client.
///
/// For `CMD_THERMAL_CHANNEL_GET_STATUS` (`0x2080_853b`), only mirrors temperature when
/// `primary_therm_ch` is known (`Some(ch)`) and present in the reply's channel mask so
/// non-GPU thermal channels (e.g. VRAM/memory channel 28) never overwrite `temp1_input`.
#[inline(never)]
pub fn mirror_control_reply(
    cmd: u32,
    params: &[u8],
    primary_therm_ch: Option<u8>,
    out: &mut HwmonSample,
) -> bool {
    mirror_control_reply_with_volt(cmd, params, primary_therm_ch, None, out)
}

/// Variant of [`mirror_control_reply`] that also mirrors `0x2080_b202` (`VOLT_RAILS_GET_STATUS`)
/// using the discovered primary logic voltage rail index.
#[inline(never)]
pub fn mirror_control_reply_with_volt(
    cmd: u32,
    params: &[u8],
    primary_therm_ch: Option<u8>,
    primary_volt_rail: Option<u8>,
    out: &mut HwmonSample,
) -> bool {
    match cmd {
        CMD_THERMAL_CHANNEL_GET_STATUS => {
            if let Some(ch) = primary_therm_ch {
                if let Some(mc) = decode_thermal_channel_status(params, Some(ch)) {
                    out.temp_mc = mc;
                    out.valid_mask |= VALID_TEMP;
                    return true;
                }
            }
        }
        CMD_PMGR_PWR_MONITOR_GET_STATUS => {
            if let Some(uw) = decode_pwr_monitor_status(params) {
                out.power_uw = uw;
                out.valid_mask |= VALID_POWER;
                return true;
            }
        }
        CMD_PMGR_PWR_POLICY_LIMIT_GET => {
            if let Some(uw) = decode_pwr_policy_limit(params) {
                out.power_cap_uw = uw;
                out.valid_mask |= VALID_POWER_CAP;
                return true;
            }
        }
        CMD_CLK_GET_INFO_V2 => {
            let (gpc, mem) = decode_clk_get_info_v2(params);
            let mut hit = false;
            if let Some(m) = gpc {
                out.gpc_mhz = m;
                out.valid_mask |= VALID_GPC_CLK;
                hit = true;
            }
            if let Some(m) = mem {
                out.mem_mhz = m;
                out.valid_mask |= VALID_MEM_CLK;
                hit = true;
            }
            return hit;
        }
        CMD_PERF_GET_UTILIZATION_V2 => {
            let (gpu, mem) = decode_perf_util_v2(params);
            let mut hit = false;
            if let Some(p) = gpu {
                out.gpu_util_pct = p;
                out.valid_mask |= VALID_GPU_UTIL;
                hit = true;
            }
            if let Some(p) = mem {
                out.mem_util_pct = p;
                out.valid_mask |= VALID_MEM_UTIL;
                hit = true;
            }
            return hit;
        }
        CMD_PERF_GET_CURRENT_PSTATE => {
            if let Some(ps) = decode_current_pstate(params) {
                out.pstate = ps;
                out.valid_mask |= VALID_PSTATE;
                return true;
            }
        }
        CMD_VOLT_RAILS_GET_STATUS => {
            if let Some(mv) = decode_volt_rails_status_mv(params, primary_volt_rail) {
                out.volt_mv = mv;
                out.valid_mask |= VALID_VOLT;
                return true;
            }
        }
        _ => {}
    }
    false
}

/// Discovery state for one static hwmon sensor metadata query (all-zero = `PROBE_PENDING`).
pub const PROBE_PENDING: u8 = 0;
pub const PROBE_READY: u8 = 1;
pub const PROBE_UNSUPPORTED: u8 = 2;

const MAX_PROBE_BACKOFF: u8 = 32;

/// Returns `true` for RM status codes indicating a control command or sub-object is permanently
/// unsupported on this GPU/VBIOS (as opposed to a transient RPC/transport/OOM/busy failure).
/// Values verified against NVIDIA 580.178.04 `common/inc/nvstatuscodes.h`.
pub const fn is_permanent_unsupported_rm_status(status: u32) -> bool {
    matches!(
        status,
        0x24 // NV_ERR_INVALID_COMMAND
        | 0x54 // NV_ERR_NOT_COMPATIBLE
        | 0x56 // NV_ERR_NOT_SUPPORTED
        | 0x57 // NV_ERR_OBJECT_NOT_FOUND
    )
}

/// Per-GPU static hwmon discovery state machine (valid all-zero).
///
/// Tracks each static query (`thermal_ch`, `temp_max`, `temp_crit`, `pwr_mon`, `pwr_policy`)
/// independently so a transient failure on one RPC never discards already-discovered sensors
/// or permanently disables discovery. Permanent unsupported responses are cached separately
/// and never retried; remaining transient failures retry with exponential backoff (1, 2, 4,
/// 8, 16, 32 polls).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HwmonDiscovery {
    pub therm_ch_state: u8,
    pub temp_max_state: u8,
    pub temp_crit_state: u8,
    /// `0x2080_852a`/`0x2080_852c` fallback for chips whose `0x2080_8546` is unsupported.
    pub therm_pol_state: u8,
    pub pwr_mon_state: u8,
    pub pwr_pol_info_state: u8,
    pub pwr_pol_limit_state: u8,
    pub volt_rail_state: u8,
    pub backoff: u8,
    pub skip_remaining: u8,
}

impl HwmonDiscovery {
    pub const fn has_pending(&self) -> bool {
        self.therm_ch_state == PROBE_PENDING
            || self.temp_max_state == PROBE_PENDING
            || self.temp_crit_state == PROBE_PENDING
            || self.therm_pol_state == PROBE_PENDING
            || self.pwr_mon_state == PROBE_PENDING
            || self.pwr_pol_info_state == PROBE_PENDING
            || self.pwr_pol_limit_state == PROBE_PENDING
            || self.volt_rail_state == PROBE_PENDING
    }

    /// Returns `true` if a poll cycle should attempt still-pending static discovery queries now.
    pub fn should_probe(&mut self) -> bool {
        if !self.has_pending() {
            return false;
        }
        if self.skip_remaining > 0 {
            self.skip_remaining -= 1;
            return false;
        }
        true
    }

    /// Updates retry backoff after a discovery pass.
    pub fn finish_probe(&mut self, made_progress: bool) {
        if !self.has_pending() {
            self.backoff = 0;
            self.skip_remaining = 0;
            return;
        }
        if made_progress {
            self.backoff = 1;
            self.skip_remaining = 0;
        } else {
            let next = if self.backoff == 0 {
                1
            } else {
                self.backoff.saturating_mul(2).min(MAX_PROBE_BACKOFF)
            };
            self.backoff = next;
            self.skip_remaining = next;
        }
    }
}

/// Sentinel for an absent R620 power/thermal channel index.
pub const R620_CH_NONE: u8 = 0xff;

/// Discovered R620 PMGR power-monitor channel indices (from `0x2080_a612`, 54352 B).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct R620PwrChannels {
    pub mask: u32,
    pub total: u8,
    pub pex12v: u8,
    pub ext12v: u8,
    pub nvvdd: u8,
    pub msvdd: u8,
}

impl Default for R620PwrChannels {
    fn default() -> Self {
        Self {
            mask: 0,
            total: R620_CH_NONE,
            pex12v: R620_CH_NONE,
            ext12v: R620_CH_NONE,
            nvvdd: R620_CH_NONE,
            msvdd: R620_CH_NONE,
        }
    }
}

/// Presence bitmask bits for [`R620PowerRails::rail_mask`].
pub const R620_RAIL_TOTAL: u32 = 1 << 0;
pub const R620_RAIL_PEX12V: u32 = 1 << 1;
pub const R620_RAIL_EXT12V: u32 = 1 << 2;
pub const R620_RAIL_NVVDD: u32 = 1 << 3;
pub const R620_RAIL_MSVDD: u32 = 1 << 4;

/// Decoded per-rail electrical snapshot from R620 `0x2080_a613` (79936 B).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct R620PowerRails {
    /// Bitmask of rails actually measured (`R620_RAIL_*`).
    pub rail_mask: u32,
    pub total_mw: u32,
    pub total_ma: u32,
    pub total_mv: u32,
    pub pex12v_mw: u32,
    pub pex12v_ma: u32,
    pub pex12v_mv: u32,
    pub ext12v_mw: u32,
    pub ext12v_ma: u32,
    pub ext12v_mv: u32,
    pub nvvdd_mw: u32,
    pub nvvdd_ma: u32,
    pub nvvdd_mv: u32,
    pub msvdd_mw: u32,
    pub msvdd_ma: u32,
    pub msvdd_mv: u32,
}

/// Decoded live thermal channels from R620 `0x2080_852b` (3324 B).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct R620ThermalStatus {
    pub core_mc: Option<i32>,
    pub hotspot_mc: Option<i32>,
    pub mem_mc: Option<i32>,
    pub hotspot_max_mc: Option<i32>,
    pub mem_max_mc: Option<i32>,
}

/// Parses R620 `0x2080_a612` (`PMGR_PWR_MONITOR_GET_INFO`, 54352 B).
/// Channel descriptors start at `+0x1c` with 328-byte stride; `buf[base + 1]` is `pwrRail`.
pub fn parse_r620_pwr_monitor_info(buf: &[u8]) -> Option<R620PwrChannels> {
    if buf.len() < 28 + 328 {
        return None;
    }
    let mask = rd32(buf, 0x08)?;
    if mask == 0 {
        return None;
    }
    let mut out = R620PwrChannels {
        mask,
        ..R620PwrChannels::default()
    };
    for ch in 0u8..32 {
        if (mask & (1u32 << ch)) == 0 {
            continue;
        }
        let base = 28 + usize::from(ch) * 328;
        if base + 2 > buf.len() {
            break;
        }
        let rail = buf[base + 1];
        match rail {
            0xf5 if out.total == R620_CH_NONE => out.total = ch,
            0xff | 0xfe if out.pex12v == R620_CH_NONE => out.pex12v = ch,
            0xda | 0xe2 | 0xfb if out.ext12v == R620_CH_NONE => out.ext12v = ch,
            0x01 if out.nvvdd == R620_CH_NONE => out.nvvdd = ch,
            0x10 if out.msvdd == R620_CH_NONE => out.msvdd = ch,
            0x0d if out.msvdd == R620_CH_NONE => out.msvdd = ch,
            _ => {}
        }
    }
    Some(out)
}

/// Encodes an R620 `0x2080_a613` (`PMGR_PWR_MONITOR_GET_STATUS`, 79936 B) request.
pub fn encode_r620_pwr_monitor_status_req(buf: &mut [u8], channel_mask: u32) -> bool {
    if buf.len() < LEN_PMGR_PWR_MONITOR_GET_STATUS_R620 || channel_mask == 0 {
        return false;
    }
    wr32(buf, 0x00, 0x01);
    wr32(buf, 0x04, channel_mask);
    true
}

/// Decodes R620 `0x2080_a613` per-channel `(power_mW, current_mA, voltage_mV)`.
/// Channel entries start at `+40` with 600-byte stride; tuple `(mW, mA, uV)` sits at `+24..+36`.
pub fn decode_r620_pwr_monitor_status(buf: &[u8], ch: &R620PwrChannels) -> Option<R620PowerRails> {
    if buf.len() < 40 + 600 || ch.mask == 0 {
        return None;
    }
    let read_ch = |idx: u8| -> Option<(u32, u32, u32)> {
        if idx >= 32 || (ch.mask & (1u32 << idx)) == 0 {
            return None;
        }
        let base = 40 + usize::from(idx) * 600;
        if base + 36 > buf.len() {
            return None;
        }
        let mw = rd32(buf, base + 24)?;
        let ma = rd32(buf, base + 28)?;
        let uv = rd32(buf, base + 32)?;
        Some((mw, ma, uv / 1000))
    };
    let mut out = R620PowerRails::default();
    if let Some((mw, ma, mv)) = read_ch(ch.total) {
        if mw > 0 || ma > 0 || mv > 0 {
            out.total_mw = mw;
            out.total_ma = ma;
            out.total_mv = mv;
            out.rail_mask |= R620_RAIL_TOTAL;
        }
    } else if let Some(tot) = rd32(buf, 36).filter(|&v| v > 0) {
        out.total_mw = tot;
        out.rail_mask |= R620_RAIL_TOTAL;
    }
    if let Some((mw, ma, mv)) = read_ch(ch.pex12v) {
        if mw > 0 || ma > 0 || mv > 0 {
            out.pex12v_mw = mw;
            out.pex12v_ma = ma;
            out.pex12v_mv = mv;
            out.rail_mask |= R620_RAIL_PEX12V;
        }
    }
    if let Some((mw, ma, mv)) = read_ch(ch.ext12v) {
        if mw > 0 || ma > 0 || mv > 0 {
            out.ext12v_mw = mw;
            out.ext12v_ma = ma;
            out.ext12v_mv = mv;
            out.rail_mask |= R620_RAIL_EXT12V;
        }
    }
    if let Some((mw, ma, mv)) = read_ch(ch.nvvdd) {
        if mw > 0 || ma > 0 || mv > 0 {
            out.nvvdd_mw = mw;
            out.nvvdd_ma = ma;
            out.nvvdd_mv = mv;
            out.rail_mask |= R620_RAIL_NVVDD;
        }
    }
    if let Some((mw, ma, mv)) = read_ch(ch.msvdd) {
        if mw > 0 || ma > 0 || mv > 0 {
            out.msvdd_mw = mw;
            out.msvdd_ma = ma;
            out.msvdd_mv = mv;
            out.rail_mask |= R620_RAIL_MSVDD;
        }
    }
    (out.rail_mask != 0).then_some(out)
}

/// Encodes an R620 `0x2080_852b` (`THERMAL_POLICY_GET_STATUS`) or `0x2080_852c` (`GET_CONTROL`) request.
pub fn encode_r620_boardobj_req(buf: &mut [u8], mask: u32) -> bool {
    if buf.len() < 8 || mask == 0 {
        return false;
    }
    wr32(buf, 0x00, 0x01);
    wr32(buf, 0x04, mask);
    true
}

/// Decodes R620 `(target_mc, slowdown_mc, shutdown_mc)` from `0x2080_852c` (`THERMAL_POLICY_GET_CONTROL`).
/// Header holds signed S24.8 offsets at `+0x18` and `+0x1c` relative to policy `gpu_max_idx` limit at `0x24 + 0x58*idx`.
pub fn decode_r620_thermal_policy_limits(buf: &[u8], gpu_max_idx: u8) -> Option<(i32, i32, i32)> {
    let off = 0x24 + 0x58 * usize::from(gpu_max_idx);
    let max_mc = fxp24_8_to_millic_i64(rd32(buf, off)? as i32);
    if !(30_000..=150_000).contains(&max_mc) {
        return None;
    }
    let abs = |o: usize| -> Option<i64> {
        let raw = rd32(buf, o)? as i32;
        (raw != 0xff00).then_some(max_mc - fxp24_8_to_millic_i64(raw))
    };
    let (a, b) = (abs(0x18)?, abs(0x1c)?);
    let (lo, hi) = (a.min(b), a.max(b));
    ((30_000..=150_000).contains(&lo) && hi <= 150_000 && lo != hi).then_some((
        max_mc as i32,
        lo as i32,
        hi as i32,
    ))
}

/// Decodes R620 `0x2080_852b` (`THERMAL_POLICY_GET_STATUS`, 3324 B).
/// Each policy `idx` sits at `0x2fc + idx * 0xa0` with current S24.8 temp at `+4` and limit at `+0x3c`.
pub fn decode_r620_thermal_policy_status(buf: &[u8], mask: u32) -> R620ThermalStatus {
    let mut out = R620ThermalStatus::default();
    let read_pol = |idx: u8| -> Option<(i32, i32)> {
        if idx >= 16 || (mask & (1u32 << idx)) == 0 {
            return None;
        }
        let base = 0x2fc + usize::from(idx) * 0xa0;
        if base + 0x40 > buf.len() {
            return None;
        }
        let cur = fxp24_8_to_millic_i64(rd32(buf, base + 0x04)? as i32);
        let lim = fxp24_8_to_millic_i64(rd32(buf, base + 0x3c)? as i32);
        ((-40_000..=150_000).contains(&cur) && cur != 0).then_some((cur as i32, lim as i32))
    };
    if let Some((cur, _)) = read_pol(0) {
        out.core_mc = Some(cur);
    }
    if let Some((cur, lim)) = read_pol(1) {
        out.hotspot_mc = Some(cur);
        if (30_000..=150_000).contains(&lim) {
            out.hotspot_max_mc = Some(lim);
        }
    }
    if let Some((cur, lim)) = read_pol(4) {
        out.mem_mc = Some(cur);
        if (30_000..=150_000).contains(&lim) {
            out.mem_max_mc = Some(lim);
        }
    }
    out
}

/// Decodes R620 `0x2080_852f` (`FAN_COOLER_GET_STATUS`, 844 B) PWM duty percentages `(fan0_pct, fan1_pct)`.
/// Each cooler entry sits at `0x0c + idx * 0x34` with U16.16 fraction at `+0x0c`.
pub fn decode_r620_fan_cooler_pwm(buf: &[u8], mask: u32) -> Option<(u8, u8)> {
    if buf.len() < 0x0c + 0x34 || mask == 0 {
        return None;
    }
    let read_pct = |idx: u8| -> Option<u8> {
        if idx >= 16 || (mask & (1u32 << idx)) == 0 {
            return None;
        }
        let base = 0x0c + usize::from(idx) * 0x34;
        if base + 0x10 > buf.len() {
            return None;
        }
        let fxp16 = rd32(buf, base + 0x0c)?;
        if fxp16 > 0x1_0000 {
            return None;
        }
        let pct = ((u64::from(fxp16) * 100 + 32_768) >> 16).min(100) as u8;
        Some(pct)
    };
    let f0 = read_pct(0)?;
    let f1 = read_pct(1).unwrap_or(0);
    Some((f0, f1))
}

/// Encodes `NV2080_CTRL_CMD_FB_GET_INFO_V2` (`0x2080_1303`) for `(BUS_WIDTH, RAM_TYPE, L2CACHE_SIZE, MEMORYINFO_VENDOR_ID)`.
pub fn encode_r620_fb_info_v2_req(buf: &mut [u8]) -> bool {
    if buf.len() < LEN_FB_GET_INFO_V2 {
        return false;
    }
    wr32(buf, 0, 4);
    wr32(buf, 4, 0x0b); // BUS_WIDTH
    wr32(buf, 12, 0x0d); // RAM_TYPE
    wr32(buf, 20, 0x1b); // L2CACHE_SIZE (bytes)
    wr32(buf, 28, 0x1c); // MEMORYINFO_VENDOR_ID
    true
}

/// Decodes `(bus_bits, ram_type, l2_kib, ram_vendor)` from `0x2080_1303`.
pub fn decode_r620_fb_info_v2(buf: &[u8]) -> Option<(u32, u32, u32, u32)> {
    if buf.len() < 36 {
        return None;
    }
    let bus_bits = rd32(buf, 8)?;
    let ram_type = rd32(buf, 16)?;
    let l2_bytes = rd32(buf, 24)?;
    let ram_vendor = rd32(buf, 32)?;
    (bus_bits > 0).then_some((bus_bits, ram_type, l2_bytes / 1024, ram_vendor))
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec;

    #[test]
    fn thermal_info_status_and_event_limits_roundtrip() {
        let mut info = vec![0u8; LEN_THERMAL_CHANNEL_GET_INFO];
        info[0x24] = 2; // priChIdx[0] = 2
        assert_eq!(parse_thermal_channel_info(&info), Some(2));
        info[0x24] = 0xff;
        info[0x25] = 0xff;
        wr32(&mut info, 0x04, 0x10); // bit 4 fallback
        assert_eq!(parse_thermal_channel_info(&info), Some(4));

        let mut st = vec![0u8; LEN_THERMAL_CHANNEL_GET_STATUS];
        assert!(encode_thermal_channel_status_req(&mut st, 2));
        assert_eq!(rd32(&st, 0x04), Some(1 << 2));
        // 42.5 C = (42 << 8) + 128 = 0x2a80 -> 42500 mC
        wr32(&mut st, 0x28 + 2 * 0x38 + 4, 0x2a80);
        assert_eq!(decode_thermal_channel_status(&st, Some(2)), Some(42_500));
        assert_eq!(decode_thermal_channel_status(&st, None), Some(42_500));

        let mut ev = [0u8; LEN_THERMAL_EVENT_TEMP];
        assert!(encode_thermal_event_temp_req(
            &mut ev,
            THERMAL_EVENT_SLOWDOWN
        ));
        assert_eq!(ev[0], 0x0d);
        wr32(&mut ev, 0x04, 87 << 8);
        assert_eq!(decode_thermal_event_temp(&ev), Some(87_000));
    }

    #[test]
    fn thermal_policy_limits_ad106m() {
        let mut info = vec![0u8; LEN_THERMAL_POLICY_GET_INFO];
        wr32(&mut info, 0x08, 0x3);
        info[0x13] = 1;
        assert_eq!(parse_thermal_policy_info(&info), Some((3, 1)));
        info[0x13] = 5; // not in objMask
        assert_eq!(parse_thermal_policy_info(&info), None);

        let mut req = vec![0u8; LEN_THERMAL_POLICY_GET_CONTROL];
        assert!(encode_thermal_policy_control_req(&mut req, 3));
        assert_eq!(rd32(&req, 8), Some(3));

        // AD106M: max op 87 C, T.Limit offsets -2 (slowdown) and -12 (shutdown).
        let mut rsp = vec![0u8; LEN_THERMAL_POLICY_GET_CONTROL];
        wr32(&mut rsp, 0x24 + 88, 87 << 8);
        wr32(&mut rsp, 0x18, (-12i32 * 256) as u32);
        wr32(&mut rsp, 0x1c, (-2i32 * 256) as u32);
        assert_eq!(
            decode_thermal_policy_limits(&rsp, 1),
            Some((89_000, 99_000))
        );
        wr32(&mut rsp, 0x1c, 0xff00); // unset offset
        assert_eq!(decode_thermal_policy_limits(&rsp, 1), None);
        assert_eq!(decode_thermal_policy_limits(&rsp, 0), None); // max op 0
    }

    /// `power1_cap` stays read-only: hwmon only sees the a61f arbitrated output,
    /// so the decoder's plausibility window is the whole contract for the value.
    #[test]
    fn pwr_policy_limit_decode_bounds() {
        let mut cap = [0u8; LEN_PMGR_PWR_POLICY_LIMIT_GET];
        assert!(!encode_pwr_policy_limit_req(&mut cap, 32));
        assert!(!encode_pwr_policy_limit_req(&mut cap[..7], 1));
        for (mw, uw) in [
            (999, None),
            (1_000, Some(1_000_000)),
            (60_000, Some(60_000_000)),
            (2_000_000, Some(2_000_000_000)),
            (2_000_001, None),
        ] {
            wr32(&mut cap, 0x04, mw);
            assert_eq!(decode_pwr_policy_limit(&cap), uw, "{mw} mW");
        }
        assert_eq!(decode_pwr_policy_limit(&cap[..7]), None);
    }

    #[test]
    fn power_clocks_util_pstate_and_mirror_reply() {
        let mut mon_info = vec![0u8; 0x20];
        wr32(&mut mon_info, 0x08, 0x83);
        assert_eq!(parse_pwr_monitor_info(&mon_info), Some(0x83));

        let mut pol_info = vec![0xffu8; 0x40];
        assert_eq!(parse_pwr_policy_info(&pol_info), None);
        pol_info[0x2a] = 4; // policyIdxs[2] present -> stock sends literal 8
        assert_eq!(parse_pwr_policy_info(&pol_info), Some(8));
        pol_info[0x28] = 7; // policyIdxs[0] present -> stock sends literal 1
        assert_eq!(parse_pwr_policy_info(&pol_info), Some(1));

        let mut pwr = vec![0u8; LEN_PMGR_PWR_MONITOR_GET_STATUS];
        assert!(encode_pwr_monitor_status_req(&mut pwr, 0x83));
        wr32(&mut pwr, 0x08, 45_250); // 45.25 W
        let mut sample = HwmonSample::default();
        assert!(mirror_control_reply(
            CMD_PMGR_PWR_MONITOR_GET_STATUS,
            &pwr,
            Some(2),
            &mut sample
        ));
        assert_eq!(sample.valid_mask & VALID_POWER, VALID_POWER);
        assert_eq!(sample.power_uw, 45_250_000);

        // Thermal channel mirroring must accept only the discovered primary GPU channel (2)
        // and ignore other channels such as memory channel 28 or an undiscovered channel.
        let mut mem_th = vec![0u8; LEN_THERMAL_CHANNEL_GET_STATUS];
        assert!(encode_thermal_channel_status_req(&mut mem_th, 28));
        wr32(&mut mem_th, 0x28 + 28 * 0x38 + 4, 88 << 8); // 88 C memory temp
        assert!(!mirror_control_reply(
            CMD_THERMAL_CHANNEL_GET_STATUS,
            &mem_th,
            Some(2),
            &mut sample
        ));
        assert!(!mirror_control_reply(
            CMD_THERMAL_CHANNEL_GET_STATUS,
            &mem_th,
            None,
            &mut sample
        ));
        assert_eq!(sample.valid_mask & VALID_TEMP, 0);
        let mut gpu_th = vec![0u8; LEN_THERMAL_CHANNEL_GET_STATUS];
        assert!(encode_thermal_channel_status_req(&mut gpu_th, 2));
        wr32(&mut gpu_th, 0x28 + 2 * 0x38 + 4, 54 << 8); // 54 C GPU temp
        assert!(mirror_control_reply(
            CMD_THERMAL_CHANNEL_GET_STATUS,
            &gpu_th,
            Some(2),
            &mut sample
        ));
        assert_eq!(sample.valid_mask & VALID_TEMP, VALID_TEMP);
        assert_eq!(sample.temp_mc, 54_000);

        let mut cap = [0u8; LEN_PMGR_PWR_POLICY_LIMIT_GET];
        assert!(encode_pwr_policy_limit_req(&mut cap, 0x12));
        wr32(&mut cap, 0x04, 60_000); // 60 W laptop TGP
        assert!(mirror_control_reply(
            CMD_PMGR_PWR_POLICY_LIMIT_GET,
            &cap,
            Some(2),
            &mut sample
        ));
        assert_eq!(sample.power_cap_uw, 60_000_000);

        let mut clk = vec![0u8; LEN_CLK_GET_INFO_V2];
        assert!(encode_clk_get_info_v2_req(&mut clk));
        wr32(&mut clk, 8 + 8, 1_500_000); // 1500 MHz GPC
        wr32(&mut clk, 8 + 48 + 8, 6_001_000); // 6001 MHz MCLK
        assert!(mirror_control_reply(
            CMD_CLK_GET_INFO_V2,
            &clk,
            Some(2),
            &mut sample
        ));
        assert_eq!((sample.gpc_mhz, sample.mem_mhz), (1500, 6001));

        let mut util = vec![0u8; LEN_PERF_GET_UTILIZATION_V2];
        assert!(encode_perf_util_v2_req(&mut util));
        wr32(&mut util, 0x48c, 1); // validity word non-zero
        wr32(&mut util, 8, 73);
        wr32(&mut util, 24, 41);
        assert!(mirror_control_reply(
            CMD_PERF_GET_UTILIZATION_V2,
            &util,
            Some(2),
            &mut sample
        ));
        assert_eq!((sample.gpu_util_pct, sample.mem_util_pct), (73, 41));

        // Zero validity word at 0x48c must reject echoed selectors even with 0% values.
        let mut util_invalid = vec![0u8; LEN_PERF_GET_UTILIZATION_V2];
        assert!(encode_perf_util_v2_req(&mut util_invalid));
        assert_eq!(decode_perf_util_v2(&util_invalid), (None, None));
        let mut s_invalid = HwmonSample::default();
        assert!(!mirror_control_reply(
            CMD_PERF_GET_UTILIZATION_V2,
            &util_invalid,
            Some(2),
            &mut s_invalid
        ));
        assert_eq!(s_invalid.valid_mask, 0);

        // Non-zero validity word or samplingPeriodUs with 0% utilization must report Some(0).
        wr32(&mut util_invalid, 0x48c, 1);
        assert_eq!(decode_perf_util_v2(&util_invalid), (Some(0), Some(0)));
        wr32(&mut util_invalid, 0x48c, 0);
        wr32(&mut util_invalid, 0x488, 200_000);
        wr32(&mut util_invalid, 8, 27);
        wr32(&mut util_invalid, 24, 11);
        assert_eq!(decode_perf_util_v2(&util_invalid), (Some(27), Some(11)));

        let mut ps = [0u8; LEN_PERF_GET_CURRENT_PSTATE];
        wr32(&mut ps, 0, 1 << 8); // P8
        assert!(mirror_control_reply(
            CMD_PERF_GET_CURRENT_PSTATE,
            &ps,
            Some(2),
            &mut sample
        ));
        assert_eq!(sample.pstate, 8);
        assert_ne!(sample.valid_mask & VALID_PSTATE, 0);
    }

    #[test]
    fn rejects_invalid_or_out_of_range_payloads() {
        let mut sample = HwmonSample::default();
        assert!(!mirror_control_reply(
            CMD_PMGR_PWR_MONITOR_GET_STATUS,
            &[0u8; 4],
            Some(2),
            &mut sample
        ));
        assert!(!mirror_control_reply(
            CMD_PERF_GET_CURRENT_PSTATE,
            &[0u8; 4],
            Some(2),
            &mut sample
        ));
        assert_eq!(sample.valid_mask, 0);
        let mut pwr = vec![0u8; 16];
        wr32(&mut pwr, 0x08, 0xffff_ffff); // bus-lost sentinel
        assert_eq!(decode_pwr_monitor_status(&pwr), None);

        // Raw S24.8 value that would wrap around i32 into a plausible ~32.7 C reading must be rejected.
        let overflow_raw = 1_099_520_000i32 as u32;
        let mut st = vec![0u8; LEN_THERMAL_CHANNEL_GET_STATUS];
        assert!(encode_thermal_channel_status_req(&mut st, 0));
        wr32(&mut st, 0x28 + 4, overflow_raw);
        assert_eq!(decode_thermal_channel_status(&st, Some(0)), None);
        let mut ev = [0u8; LEN_THERMAL_EVENT_TEMP];
        assert!(encode_thermal_event_temp_req(
            &mut ev,
            THERMAL_EVENT_SLOWDOWN
        ));
        wr32(&mut ev, 0x04, overflow_raw);
        assert_eq!(decode_thermal_event_temp(&ev), None);
    }

    #[test]
    fn clock_decoder_reads_slot_31_when_count_is_32() {
        let mut clk = vec![0u8; LEN_CLK_GET_INFO_V2];
        wr32(&mut clk, 0x04, 32);
        wr32(&mut clk, 8 + 4, CLK_DOMAIN_GPCCLK);
        wr32(&mut clk, 8 + 8, 1_800_000);
        let slot31 = 8 + 31 * 48;
        wr32(&mut clk, slot31 + 4, CLK_DOMAIN_MCLK);
        wr32(&mut clk, slot31 + 8, 7_000_000);
        assert_eq!(decode_clk_get_info_v2(&clk), (Some(1800), Some(7000)));
        // Counts > 32 clamp to 32 without out-of-bounds.
        wr32(&mut clk, 0x04, 99);
        assert_eq!(decode_clk_get_info_v2(&clk), (Some(1800), Some(7000)));
    }

    #[test]
    fn discovery_retries_transient_with_backoff_and_caches_permanent() {
        let mut d = HwmonDiscovery::default();
        assert!(d.has_pending());
        // Poll 1: total transient failure -> backoff becomes 1 (skip next 1 poll).
        assert!(d.should_probe());
        d.finish_probe(false);
        assert_eq!((d.backoff, d.skip_remaining), (1, 1));
        assert!(!d.should_probe()); // skipped
        assert!(d.should_probe()); // retried
                                   // Poll 2: still failing -> backoff doubles to 2.
        d.finish_probe(false);
        assert_eq!((d.backoff, d.skip_remaining), (2, 2));
        assert!(!d.should_probe());
        assert!(!d.should_probe());
        assert!(d.should_probe());
        // Poll 3: partial progress (thermal ready, temp limits unsupported; power still pending).
        d.therm_ch_state = PROBE_READY;
        d.temp_max_state = PROBE_UNSUPPORTED;
        d.temp_crit_state = PROBE_UNSUPPORTED;
        d.therm_pol_state = PROBE_UNSUPPORTED;
        d.finish_probe(true);
        assert_eq!((d.backoff, d.skip_remaining), (1, 0));
        assert!(d.has_pending());
        // Poll 4: remaining power slots resolve -> discovery completes and never runs again.
        assert!(d.should_probe());
        d.pwr_mon_state = PROBE_READY;
        d.pwr_pol_info_state = PROBE_UNSUPPORTED;
        d.pwr_pol_limit_state = PROBE_UNSUPPORTED;
        d.volt_rail_state = PROBE_READY;
        d.finish_probe(true);
        assert!(!d.has_pending());
        assert!(!d.should_probe());
        assert!(is_permanent_unsupported_rm_status(0x24)); // NV_ERR_INVALID_COMMAND
        assert!(is_permanent_unsupported_rm_status(0x54)); // NV_ERR_NOT_COMPATIBLE
        assert!(is_permanent_unsupported_rm_status(0x56)); // NV_ERR_NOT_SUPPORTED
        assert!(is_permanent_unsupported_rm_status(0x57)); // NV_ERR_OBJECT_NOT_FOUND
        assert!(!is_permanent_unsupported_rm_status(0x51)); // NV_ERR_NO_MEMORY (transient)
        assert!(!is_permanent_unsupported_rm_status(0x40)); // NV_ERR_GENERIC (transient)
    }

    #[test]
    fn from_optional_readings_masks_only_available_measurements() {
        // Clock-only poll must never fabricate temp, power, voltage, or utilization.
        let clk_only = HwmonSample::from_optional_readings(
            None,
            None,
            Some(1_800_000),
            Some(7_000_000),
            None,
            None,
        );
        assert_eq!(clk_only.valid_mask, VALID_GPC_CLK | VALID_MEM_CLK);
        assert_eq!(clk_only.gpc_mhz, 1800);
        assert_eq!(clk_only.mem_mhz, 7000);
        assert_eq!(clk_only.temp_mc, 0);
        assert_eq!(clk_only.power_uw, 0);
        assert_eq!(clk_only.volt_mv, 0);
        assert_eq!(
            clk_only.valid_mask & (VALID_TEMP | VALID_POWER | VALID_VOLT),
            0
        );

        // Zero util is valid when present; out-of-range temp/util clamp or reject safely.
        let full = HwmonSample::from_optional_readings(
            Some(62),
            Some(185_000),
            Some(2_100_000),
            None,
            Some(0),
            Some(150),
        );
        assert_eq!(
            full.valid_mask,
            VALID_TEMP | VALID_POWER | VALID_GPC_CLK | VALID_GPU_UTIL | VALID_MEM_UTIL
        );
        assert_eq!(full.temp_mc, 62_000);
        assert_eq!(full.power_uw, 185_000_000);
        assert_eq!(full.gpc_mhz, 2100);
        assert_eq!(full.gpu_util_pct, 0);
        assert_eq!(full.mem_util_pct, 100);
        assert_eq!(full.valid_mask & VALID_VOLT, 0);
    }

    #[test]
    fn volt_rails_info_status_and_mirror_roundtrip() {
        let mut info = vec![0u8; LEN_VOLT_RAILS_GET_INFO];
        wr32(&mut info, 0x00, 0xff);
        wr32(&mut info, 0x04, 0b11);
        info[0x3f + 0x44] = VOLT_RAIL_DOMAIN_LOGIC;
        assert_eq!(parse_volt_rails_info(&info), Some((0b11, 1)));

        let mut st = vec![0u8; LEN_VOLT_RAILS_GET_STATUS];
        assert!(encode_volt_rails_status_req(&mut st, 0b11));
        wr32(&mut st, 0x24 + 0x64, 670_000);
        assert_eq!(decode_volt_rails_status_mv(&st, Some(1)), Some(670));

        let mut sample = HwmonSample::default();
        assert!(mirror_control_reply_with_volt(
            CMD_VOLT_RAILS_GET_STATUS,
            &st,
            Some(0),
            Some(1),
            &mut sample,
        ));
        assert_eq!(sample.volt_mv, 670);
        assert_ne!(sample.valid_mask & VALID_VOLT, 0);

        // Out-of-range / zero voltage is rejected safely.
        wr32(&mut st, 0x24 + 0x64, 0);
        assert_eq!(decode_volt_rails_status_mv(&st, Some(1)), None);
        wr32(&mut st, 0x24 + 0x64, 5_000_000);
        assert_eq!(decode_volt_rails_status_mv(&st, Some(1)), None);
    }

    #[test]
    fn r620_deep_power_thermal_fan_fb_decoders_match_gb203_captures() {
        // 1. PMGR_INFO (54352 B) channel discovery matching live ZOTAC RTX 5070 Ti (0x7abf)
        let mut pmi = vec![0u8; LEN_PMGR_PWR_MONITOR_GET_INFO_R620];
        let ch_mask = 0x0000_7abfu32;
        wr32(&mut pmi, 0x08, ch_mask);
        for (ch, rail) in [
            (0usize, 0xf5u8),
            (1, 0xff),
            (2, 0xda),
            (12, 0x10),
            (13, 0x01),
        ] {
            pmi[28 + ch * 328 + 1] = rail;
        }
        let ch = parse_r620_pwr_monitor_info(&pmi).expect("pmgr info");
        assert_eq!(
            (ch.total, ch.pex12v, ch.ext12v, ch.nvvdd, ch.msvdd),
            (0, 1, 2, 13, 12)
        );

        // 2. PMGR_STATUS (79936 B) live rail decode
        let mut pms = vec![0u8; LEN_PMGR_PWR_MONITOR_GET_STATUS_R620];
        assert!(encode_r620_pwr_monitor_status_req(&mut pms, ch.mask));
        let set_ch = |b: &mut [u8], idx: usize, mw: u32, ma: u32, uv: u32| {
            let base = 40 + idx * 600;
            wr32(b, base + 24, mw);
            wr32(b, base + 28, ma);
            wr32(b, base + 32, uv);
        };
        set_ch(&mut pms, 0, 230_380, 19_620, 11_739_300);
        set_ch(&mut pms, 1, 2_880, 240, 11_896_400);
        set_ch(&mut pms, 2, 227_500, 19_380, 11_742_700);
        set_ch(&mut pms, 12, 58_110, 59_600, 975_000);
        set_ch(&mut pms, 13, 101_260, 98_790, 1_025_000);
        let rails = decode_r620_pwr_monitor_status(&pms, &ch).expect("pmgr status");
        assert_eq!(
            rails.rail_mask,
            R620_RAIL_TOTAL
                | R620_RAIL_PEX12V
                | R620_RAIL_EXT12V
                | R620_RAIL_NVVDD
                | R620_RAIL_MSVDD
        );
        assert_eq!(rails.total_mw, 230_380);
        assert_eq!(
            (rails.pex12v_mv, rails.ext12v_mv, rails.ext12v_ma),
            (11_896, 11_742, 19_380)
        );
        assert_eq!(
            (rails.nvvdd_mv, rails.nvvdd_ma, rails.msvdd_mv),
            (1025, 98_790, 975)
        );

        // PCIe-slot-only snapshot is valid, records only R620_RAIL_PEX12V, and an empty reply is None.
        let pex_only_ch = R620PwrChannels {
            mask: 1 << 1,
            pex12v: 1,
            ..R620PwrChannels::default()
        };
        let empty_pms = vec![0u8; LEN_PMGR_PWR_MONITOR_GET_STATUS_R620];
        assert_eq!(
            decode_r620_pwr_monitor_status(&empty_pms, &pex_only_ch),
            None
        );
        let mut pex_pms = vec![0u8; LEN_PMGR_PWR_MONITOR_GET_STATUS_R620];
        set_ch(&mut pex_pms, 1, 14_200, 1_190, 11_930_000);
        let pex_rails = decode_r620_pwr_monitor_status(&pex_pms, &pex_only_ch)
            .expect("PCIe-only rail snapshot must succeed");
        assert_eq!(pex_rails.rail_mask, R620_RAIL_PEX12V);
        assert_eq!(pex_rails.pex12v_mv, 11_930);

        // 3. THERMAL_POLICY_GET_CONTROL (88 / 90 / 93 C) + GET_STATUS (Core / Hotspot / GDDR7)
        let mut tpc = vec![0u8; LEN_THERMAL_POLICY_GET_CONTROL];
        assert!(encode_r620_boardobj_req(&mut tpc, 0x13));
        wr32(&mut tpc, 0x18, (-512i32) as u32); // -2 C -> 90 C slowdown
        wr32(&mut tpc, 0x1c, (-1280i32) as u32); // -5 C -> 93 C shutdown
        wr32(&mut tpc, 0x24, 88 * 256);
        assert_eq!(
            decode_r620_thermal_policy_limits(&tpc, 0),
            Some((88_000, 90_000, 93_000))
        );

        let mut tps = vec![0u8; LEN_THERMAL_POLICY_GET_STATUS_R620];
        assert!(encode_r620_boardobj_req(&mut tps, 0x13));
        wr32(&mut tps, 0x300, 63 * 256);
        wr32(&mut tps, 0x3a0, 71 * 256 + 64);
        wr32(&mut tps, 0x3d8, 105 * 256);
        wr32(&mut tps, 0x580, 76 * 256);
        wr32(&mut tps, 0x5b8, 105 * 256);
        let th = decode_r620_thermal_policy_status(&tps, 0x13);
        assert_eq!(th.core_mc, Some(63_000));
        assert_eq!(th.hotspot_mc, Some(71_250));
        assert_eq!(th.mem_mc, Some(76_000));
        assert_eq!(
            (th.hotspot_max_mc, th.mem_max_mc),
            (Some(105_000), Some(105_000))
        );

        // 4. FAN_COOLER_GET_STATUS PWM %
        let mut fcs = vec![0u8; LEN_FAN_COOLER_GET_STATUS_R620];
        wr32(&mut fcs, 0x0c + 0x0c, 19_661); // 30%
        wr32(&mut fcs, 0x40 + 0x0c, 26_214); // 40%
        assert_eq!(decode_r620_fan_cooler_pwm(&fcs, 0x3), Some((30, 40)));

        // 5. FB_GET_INFO_V2 (256-bit GDDR7 48MiB L2 SK Hynix)
        let mut fb = vec![0u8; LEN_FB_GET_INFO_V2];
        assert!(encode_r620_fb_info_v2_req(&mut fb));
        wr32(&mut fb, 8, 256);
        wr32(&mut fb, 16, 21);
        wr32(&mut fb, 24, 50_331_648);
        wr32(&mut fb, 32, 6);
        assert_eq!(decode_r620_fb_info_v2(&fb), Some((256, 21, 49_152, 6)));
    }
}
