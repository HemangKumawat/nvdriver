//! The log behind the utilisation samples of NVML, `0x20802096`
//! (`NV2080_CTRL_CMD_PERF_GET_GPUMON_PERFMON_UTIL_SAMPLES_V2`). Layout, units and the rules of the ring are those of
//! `ctrl2080perf.h` and `ctrl2080gpumon.h` in NVIDIA's open-gpu-kernel-modules. The header words and the words of an
//! engine without a process are those of a Tesla P100 under stock 580.178.04 (observed on 2026-12-25).
use crate::gpu::pmu_pmgr::VideoUtil;
use crate::le::idx::{put_u32, put_u64, u32 as get_u32, u64 as get_u64, zero};
use crate::rmapi::status;
use nv_rs_abi::NvStatus;

/// `NV2080_CTRL_PERF_GPUMON_SAMPLE_COUNT_PERFMON_UTIL`.
const SAMPLES: usize = 72;
/// The type, the size of the ring in bytes, a count that stays 0, and the tracker.
const HEADER_BYTES: usize = 16;
/// A sample is its time and one block for each of FB, GR, NVENC, NVDEC, NVJPG and NVOFA.
const ENGINES: usize = 6;
const FB: usize = 0;
const GR: usize = 1;
const NVENC: usize = 2;
const NVDEC: usize = 3;
const ENGINE_BYTES: usize = 128;
/// In an engine block (`NV2080_CTRL_PERF_GPUMON_ENGINE_UTIL_SAMPLE`): `procId`, `subProcessID`,
/// `subProcessName[NV_SUBPROC_NAME_MAX_LENGTH]` and the 8-aligned `pOsPidInfo`.
const PROC_ID: usize = 8;
const SUB_PROCESS_ID: usize = 12;
const SUB_PROCESS_NAME: usize = 16;
const SUB_PROCESS_NAME_BYTES: usize = 100;
const OS_PID_INFO: usize = 120;
const SAMPLE_BYTES: usize = 8 + ENGINES * ENGINE_BYTES;
/// `NV2080_CTRL_GPUMON_SAMPLE_TYPE_PERFMON_UTIL`.
const PERFMON_UTIL: u8 = 2;
/// `NV2080_GPUMON_PID_INVALID`.
const PID_INVALID: u32 = u32::MAX;
/// Stock's second word of every block, the scale of a vGPU.
const VGPU_SCALE: u32 = 1;
/// A full ring holds at least the last 10 seconds, however often the telemetry runs.
const MIN_GAP_NS: u64 = 10_000_000_000_u64.div_ceil(SAMPLES as u64 - 1);

/// A ring of the last utilisation readings of one GPU. The live telemetry fills it with the values that
/// `0x2080a097` answers (stock divergence SD-254).
pub struct UtilLog {
    /// PTIMER times. PTIMER runs on wall time, like the times of stock.
    times_ns: [u64; SAMPLES],
    fb_pct: [u8; SAMPLES],
    gr_pct: [u8; SAMPLES],
    video_pct: [[u8; 2]; SAMPLES],
    /// Where the next sample goes.
    place: usize,
    /// How many samples are in the ring; they are the first ones.
    used: usize,
}

impl UtilLog {
    pub const EMPTY: Self = Self {
        times_ns: [0; SAMPLES],
        fb_pct: [0; SAMPLES],
        gr_pct: [0; SAMPLES],
        video_pct: [[0; 2]; SAMPLES],
        place: 0,
        used: 0,
    };

    pub fn clear(&mut self) {
        self.place = 0;
        self.used = 0;
    }

    /// Adds a reading, unless the last sample is too fresh.
    pub fn note(&mut self, fb_pct: u32, gr_pct: u32, video: VideoUtil, time_ns: u64) {
        if self.used != 0 {
            let last = self.times_ns[(self.place + SAMPLES - 1) % SAMPLES];
            match time_ns.checked_sub(last) {
                Some(gap) if gap < MIN_GAP_NS => return,
                Some(_) => {}
                // PTIMER was set back: the times in the ring no longer compare with it.
                None => self.clear(),
            }
        }
        self.times_ns[self.place] = time_ns;
        self.fb_pct[self.place] = fb_pct.min(100) as u8;
        self.gr_pct[self.place] = gr_pct.min(100) as u8;
        self.video_pct[self.place] =
            [video.encoder, video.decoder].map(|pct| pct.unwrap_or(0).min(100) as u8);
        self.place = (self.place + 1) % SAMPLES;
        self.used = (self.used + 1).min(SAMPLES);
    }

    /// The reply. The tracker is the byte offset of the next sample in the ring: in a full ring that is the oldest
    /// one, else a zeroed one, and the samples are those before it. The count is 0, as stock leaves it with a full
    /// ring. Which process kept an engine busy is not known, so none is named.
    pub fn reply(&self, params: &mut [u8]) -> NvStatus {
        if params.len() != HEADER_BYTES + SAMPLES * SAMPLE_BYTES {
            return status::INVALID_PARAM_STRUCT;
        }
        zero(params);
        params[0] = PERFMON_UTIL;
        put_u32(params, 4, (SAMPLES * SAMPLE_BYTES) as u32);
        put_u32(params, 12, (self.place * SAMPLE_BYTES) as u32);
        for i in 0..self.used {
            let sample = HEADER_BYTES + i * SAMPLE_BYTES;
            put_u64(params, sample, self.times_ns[i]);
            for engine in 0..ENGINES {
                let block = sample + 8 + engine * ENGINE_BYTES;
                let pct = match engine {
                    FB => self.fb_pct[i],
                    GR => self.gr_pct[i],
                    NVENC => self.video_pct[i][0],
                    NVDEC => self.video_pct[i][1],
                    _ => 0,
                };
                put_u32(params, block, u32::from(pct) * 100);
                put_u32(params, block + 4, VGPU_SCALE);
                put_u32(params, block + 8, PID_INVALID);
                put_u32(params, block + 12, PID_INVALID);
            }
        }
        status::OK
    }
}

/// Which CPU-RM's handling of GSP-RM's samples a caller gets: that of the release the caller's file negotiated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PidRule {
    /// 580.178.04 `subdeviceCtrlCmdPerfGetGpumonPerfmonUtilSamplesV2_KERNEL` (`kern_perf_ctrl.c:95-172`): a caller in the init PID
    /// namespace gets the reply as GSP-RM gave it; otherwise a process its namespace sees is named by its number
    /// there, and one it does not see keeps its number in the init namespace.
    R580,
    /// 620.85.02 (`kern_perf_ctrl.c:128-174`, `_kernPerfCtrlSanitizeGpumonEngineUtilSample` `:41-70`): the number of samples is checked
    /// for every caller, a process outside the caller's namespace becomes `NV2080_GPUMON_PID_INVALID` (its vGPU
    /// process too, and its name is cleared), and no kernel pointer is returned.
    R620,
}

/// The kernel side of `0x20802096` on a GPU with GSP-RM, after GSP-RM has filled the samples: the processes as the
/// caller's PID namespace sees them.
///
/// GSP-RM hands back in each sample's `pOsPidInfo` the value it got with the root of the client whose work the sample
/// shows (`NV0000_ALLOC_PARAMETERS.pOsPidInfo`, `NV_RM_RPC_ALLOC_SHARE_DEVICE_FWCLIENT`, 580.178.04 `rpc.h:76`), and 0
/// for a kernel client. Stock gives it a counted `struct pid *` and translates through it (`osFindNsPid`, `pid_vnr`);
/// this driver gives it a token that names the root and keeps the `struct pid` itself (stock divergence SD-285).
/// `token_ns_pid` gives the number of a token's process in the caller's namespace (`pid_vnr` of its `struct pid`), 0
/// when the token names no root of this driver or the namespace cannot see the process. A number GSP-RM has reused for
/// another process is never looked up.
pub fn sanitize_pids(
    params: &mut [u8],
    rule: PidRule,
    in_init_ns: bool,
    token_ns_pid: impl Fn(u64) -> u32,
) -> NvStatus {
    if params.len() != HEADER_BYTES + SAMPLES * SAMPLE_BYTES {
        return status::INVALID_PARAM_STRUCT;
    }
    if rule == PidRule::R580 && in_init_ns {
        return status::OK;
    }
    let entries = get_u32(params, 4) as usize / SAMPLE_BYTES;
    if entries > SAMPLES {
        return status::BUFFER_TOO_SMALL;
    }
    for i in 0..entries {
        for engine in 0..ENGINES {
            let block = HEADER_BYTES + i * SAMPLE_BYTES + 8 + engine * ENGINE_BYTES;
            let block = &mut params[block..block + ENGINE_BYTES];
            let token = get_u64(block, OS_PID_INFO);
            // no process, or a kernel client's: stock leaves the block as it is
            if token == 0 {
                continue;
            }
            // only 620 gets here for a caller in the init namespace, which keeps GSP-RM's number
            let seen = if in_init_ns {
                None
            } else {
                Some(token_ns_pid(token))
            };
            match (rule, seen) {
                (_, Some(seen @ 1..)) => put_u32(block, PROC_ID, seen),
                // 580 leaves the number and the token of a process the caller cannot see
                (PidRule::R580, _) => continue,
                (PidRule::R620, Some(0)) => {
                    put_u32(block, PROC_ID, PID_INVALID);
                    put_u32(block, SUB_PROCESS_ID, PID_INVALID);
                    zero(&mut block[SUB_PROCESS_NAME..SUB_PROCESS_NAME + SUB_PROCESS_NAME_BYTES]);
                }
                (PidRule::R620, None) => {}
            }
            put_u64(block, OS_PID_INFO, 0);
        }
    }
    status::OK
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::le::idx::{u32 as word, u64 as dword};
    extern crate std;
    use std::vec::Vec;

    const BYTES: usize = HEADER_BYTES + SAMPLES * SAMPLE_BYTES;
    /// The token of a root whose process the caller's namespace sees as 7.
    const SEEN: u64 = 0x11;
    /// The token of a root whose process the caller's namespace does not see.
    const HIDDEN: u64 = 0x12;
    /// A token that names no root any more: its client was freed, its process may be gone.
    const GONE: u64 = 0x13;

    fn block_at(sample: usize, engine: usize) -> usize {
        HEADER_BYTES + sample * SAMPLE_BYTES + 8 + engine * ENGINE_BYTES
    }

    /// A full ring as GSP-RM fills it: the process and token of GR in sample 0 are `gr0`, in sample 1 `gr1`; every
    /// other block has none. Every block has a name, so what is cleared shows.
    fn reply(gr0: (u32, u64), gr1: (u32, u64)) -> Vec<u8> {
        let mut params = std::vec![0u8; BYTES];
        params[0] = PERFMON_UTIL;
        put_u32(&mut params, 4, (SAMPLES * SAMPLE_BYTES) as u32);
        for sample in 0..SAMPLES {
            for engine in 0..ENGINES {
                let at = block_at(sample, engine);
                let (pid, token) = match (sample, engine) {
                    (0, GR) => gr0,
                    (1, GR) => gr1,
                    _ => (PID_INVALID, 0),
                };
                put_u32(&mut params, at, 4200);
                put_u32(&mut params, at + 4, VGPU_SCALE);
                put_u32(&mut params, at + PROC_ID, pid);
                put_u32(&mut params, at + SUB_PROCESS_ID, 0);
                params[at + SUB_PROCESS_NAME] = b'x';
                put_u64(&mut params, at + OS_PID_INFO, token);
            }
        }
        params
    }

    /// `procId`, `subProcessID`, the first byte of the name and the token of a block.
    fn block(params: &[u8], sample: usize, engine: usize) -> (u32, u32, u8, u64) {
        let at = block_at(sample, engine);
        (
            word(params, at + PROC_ID),
            word(params, at + SUB_PROCESS_ID),
            params[at + SUB_PROCESS_NAME],
            dword(params, at + OS_PID_INFO),
        )
    }

    /// The process of a token in the caller's namespace. Only `SEEN` has one there, whatever number GSP-RM gives.
    fn token_ns_pid(token: u64) -> u32 {
        match token {
            SEEN => 7,
            _ => 0,
        }
    }

    #[test]
    fn a_caller_in_the_init_namespace_gets_the_processes_of_gsp_rm() {
        let mut params = reply((4242, SEEN), (4343, GONE));
        assert_eq!(
            sanitize_pids(&mut params, PidRule::R620, true, token_ns_pid),
            status::OK
        );
        // the numbers stay, even of a root that is gone, and no block keeps a token
        assert_eq!(block(&params, 0, GR), (4242, 0, b'x', 0));
        assert_eq!(block(&params, 1, GR), (4343, 0, b'x', 0));
        assert_eq!(block(&params, 0, FB), (PID_INVALID, 0, b'x', 0));
        assert_eq!(
            block(&params, SAMPLES - 1, ENGINES - 1),
            (PID_INVALID, 0, b'x', 0)
        );
        // 580 leaves the reply of an init-namespace caller alone
        let mut params = reply((4242, SEEN), (4343, GONE));
        let before = params.clone();
        assert_eq!(
            sanitize_pids(&mut params, PidRule::R580, true, token_ns_pid),
            status::OK
        );
        assert_eq!(params, before);
    }

    #[test]
    fn a_caller_in_another_namespace_gets_its_own_numbers() {
        let mut params = reply((4242, SEEN), (4343, HIDDEN));
        assert_eq!(
            sanitize_pids(&mut params, PidRule::R620, false, token_ns_pid),
            status::OK
        );
        assert_eq!(block(&params, 0, GR), (7, 0, b'x', 0));
        // a process the caller does not see is none, in the vGPU too, and loses its name
        assert_eq!(block(&params, 1, GR), (PID_INVALID, PID_INVALID, 0, 0));
        assert_eq!(block(&params, 0, FB), (PID_INVALID, 0, b'x', 0));
        // 580: a process the caller does not see keeps its number and its token, a block without one is not touched
        let mut params = reply((4242, SEEN), (4343, HIDDEN));
        assert_eq!(
            sanitize_pids(&mut params, PidRule::R580, false, token_ns_pid),
            status::OK
        );
        assert_eq!(block(&params, 0, GR), (7, 0, b'x', 0));
        assert_eq!(block(&params, 1, GR), (4343, 0, b'x', HIDDEN));
        assert_eq!(block(&params, 0, FB), (PID_INVALID, 0, b'x', 0));
    }

    /// The process of a sample is found by its token, never by the number GSP-RM gives: a number in use by another
    /// process names nothing when the root of the token is gone, and a live root names its own process whatever the
    /// number.
    #[test]
    fn the_token_names_the_process_not_the_number() {
        let mut params = reply((4242, GONE), (4343, SEEN));
        assert_eq!(
            sanitize_pids(&mut params, PidRule::R620, false, |token| {
                assert_ne!(token, 0, "a block without a token is not looked up");
                token_ns_pid(token)
            }),
            status::OK
        );
        assert_eq!(block(&params, 0, GR), (PID_INVALID, PID_INVALID, 0, 0));
        assert_eq!(block(&params, 1, GR), (7, 0, b'x', 0));
        let mut params = reply((4242, GONE), (4343, SEEN));
        assert_eq!(
            sanitize_pids(&mut params, PidRule::R580, false, token_ns_pid),
            status::OK
        );
        assert_eq!(block(&params, 0, GR), (4242, 0, b'x', GONE));
        assert_eq!(block(&params, 1, GR), (7, 0, b'x', 0));
    }

    /// A block of a kernel client carries no token (stock: no `pOsPidInfo`) and stays as GSP-RM gave it, whatever its
    /// number.
    #[test]
    fn a_block_without_a_token_is_left_alone() {
        for rule in [PidRule::R620, PidRule::R580] {
            let mut params = reply((4242, 0), (PID_INVALID, 0));
            let before = params.clone();
            assert_eq!(
                sanitize_pids(&mut params, rule, false, |_| unreachable!()),
                status::OK
            );
            assert_eq!(params, before, "{rule:?}");
        }
    }

    #[test]
    fn a_ring_larger_than_the_samples_is_refused() {
        let mut params = reply((4242, SEEN), (4343, HIDDEN));
        put_u32(&mut params, 4, ((SAMPLES + 1) * SAMPLE_BYTES) as u32);
        assert_eq!(
            sanitize_pids(&mut params, PidRule::R620, true, token_ns_pid),
            status::BUFFER_TOO_SMALL
        );
        assert_eq!(
            sanitize_pids(&mut params, PidRule::R580, false, token_ns_pid),
            status::BUFFER_TOO_SMALL
        );
        // 580 does not count the samples for a caller in the init namespace
        assert_eq!(
            sanitize_pids(&mut params, PidRule::R580, true, token_ns_pid),
            status::OK
        );
        // only the samples bufSize covers are looked at
        let mut params = reply((4242, SEEN), (4343, HIDDEN));
        put_u32(&mut params, 4, SAMPLE_BYTES as u32);
        assert_eq!(
            sanitize_pids(&mut params, PidRule::R620, false, token_ns_pid),
            status::OK
        );
        assert_eq!(block(&params, 0, GR), (7, 0, b'x', 0));
        assert_eq!(block(&params, 1, GR), (4343, 0, b'x', HIDDEN));
        let mut short = std::vec![0u8; BYTES - 8];
        assert_eq!(
            sanitize_pids(&mut short, PidRule::R620, true, token_ns_pid),
            status::INVALID_PARAM_STRUCT
        );
    }
}
