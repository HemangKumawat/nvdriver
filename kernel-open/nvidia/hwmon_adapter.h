/* SPDX-License-Identifier: MIT */
#ifndef NV_RS_HWMON_ADAPTER_H
#define NV_RS_HWMON_ADAPTER_H

#include <linux/types.h>

struct device;
struct pci_dev;

/* Bitmask bits for nv_rs_hwmon_sample::valid_mask (must match gpu::hwmon_telemetry). */
#define NV_RS_HWMON_VALID_TEMP      (1u << 0)
#define NV_RS_HWMON_VALID_TEMP_MAX  (1u << 1)
#define NV_RS_HWMON_VALID_TEMP_CRIT (1u << 2)
#define NV_RS_HWMON_VALID_POWER     (1u << 3)
#define NV_RS_HWMON_VALID_POWER_CAP (1u << 4)
#define NV_RS_HWMON_VALID_VOLT      (1u << 5)
#define NV_RS_HWMON_VALID_GPC_CLK   (1u << 6)
#define NV_RS_HWMON_VALID_MEM_CLK   (1u << 7)
#define NV_RS_HWMON_VALID_GPU_UTIL     (1u << 8)
#define NV_RS_HWMON_VALID_MEM_UTIL     (1u << 9)
#define NV_RS_HWMON_VALID_PSTATE       (1u << 10)
#define NV_RS_HWMON_VALID_TEMP_HOTSPOT (1u << 11)
#define NV_RS_HWMON_VALID_TEMP_MEM     (1u << 12)
#define NV_RS_HWMON_VALID_PIN_TELEMETRY (1u << 13)

#define NV_RS_HWMON_PIN_COUNT 6u
#define NV_RS_HWMON_PIN_SRC_NONE 0u
#define NV_RS_HWMON_PIN_SRC_PMGR_RAIL 1u
#define NV_RS_HWMON_PIN_SRC_12VHPWR 2u
#define NV_RS_HWMON_PIN_GUARD_OVERCURRENT (1u << 0)
#define NV_RS_HWMON_PIN_GUARD_IMBALANCE   (1u << 1)
#define NV_RS_HWMON_12VHPWR_CRIT_MA 9500

/* Not a channel: the provider measures the limits at every poll, so a limit bit it
 * leaves out of a successful sample means there is no current value. */
#define NV_RS_HWMON_VALID_LIMITS_LIVE  (1u << 14)
/* Not a channel: source_time_ms and source_deadline_ms date the sample's values
 * from their measurement (the RUSD provider); without it they are dated at the
 * poll. */
#define NV_RS_HWMON_VALID_SOURCE_AGE   (1u << 15)

/* Layout-identical to Rust `nv_rs_core::gpu::hwmon_telemetry::HwmonSample` (128 bytes). */
struct nv_rs_hwmon_sample {
    u32 valid_mask;
    s32 temp_mc;
    s32 temp_max_mc;
    s32 temp_crit_mc;
    u64 power_uw;
    u64 power_cap_uw;
    u32 volt_mv;
    u32 gpc_mhz;
    u32 mem_mhz;
    u32 gpu_util_pct;
    u32 mem_util_pct;
    u32 pstate;
    s32 temp_hotspot_mc;
    s32 temp_mem_mc;
    u8 pin_valid_mask;
    u8 pin_source;
    u8 pin_guard_flags;
    u8 _pin_pad;
    u32 curr_pin_ma[NV_RS_HWMON_PIN_COUNT];
    u32 in_pin_mv[NV_RS_HWMON_PIN_COUNT];
    u32 pin_acq_age_ms;
    /* With NV_RS_HWMON_VALID_SOURCE_AGE, on CLOCK_MONOTONIC (ktime_get_ns) in
     * milliseconds, the low 32 bits: when the oldest value was measured, and the
     * time after which the source serves none of the values. Absolute, so a
     * delay between the provider and the adapter does not extend their life;
     * compared with the clock modulo 2^32. */
    u32 source_time_ms;
    u32 source_deadline_ms;
};

/* Bitmask bits for nv_rs_llm_health::valid_mask (must match kernel::ga10x::LLM_VALID_*). */
#define NV_RS_LLM_VALID_FAN        (1u << 0)
#define NV_RS_LLM_VALID_VID_UTIL   (1u << 1)
#define NV_RS_LLM_VALID_THROTTLE   (1u << 2)
#define NV_RS_LLM_VALID_ECC        (1u << 3)
#define NV_RS_LLM_VALID_PCIE       (1u << 4)
#define NV_RS_LLM_VALID_CLK_BOUNDS (1u << 5)
#define NV_RS_LLM_VALID_VRAM_FREE  (1u << 6)
#define NV_RS_LLM_VALID_FAN1       (1u << 7)
#define NV_RS_LLM_VALID_GPC_BOUNDS (1u << 8)
#define NV_RS_LLM_VALID_MEM_BOUNDS (1u << 9)

/* Layout-identical to Rust `kernel::ga10x::LlmHealth` (128 bytes, explicit padding). */
struct nv_rs_llm_health {
    u32 valid_mask;
    u8 gsp_running;
    u8 rusd_linked;
    u8 in_lockdown;
    u8 gmc_mode;
    u32 gsp_init_ms;
    u32 xid_count;
    u32 last_xid;
    u32 fan_rpm_0;
    u32 fan_rpm_1;
    u32 nvenc_util_pct;
    u32 nvdec_util_pct;
    u32 throttle_reasons;
    u32 pcie_gen;
    u32 pcie_corr_errors;
    u32 pcie_fatal_errors;
    s32 clk_gpc_min_mhz;
    s32 clk_gpc_max_mhz;
    s32 clk_mem_min_mhz;
    s32 clk_mem_max_mhz;
    u32 reserved_pad;
    u64 rpc_ok_count;
    u64 rpc_err_count;
    u64 ecc_corrected;
    u64 ecc_uncorrected;
    u64 vram_total_bytes;
    u64 vram_free_bytes;
    u64 bar1_size_bytes;
};

/* Bitmask bits for nv_rs_deep_telemetry::valid_mask (must match kernel::ga10x::DEEP_VALID_*). */
#define NV_RS_DEEP_VALID_RAILS      (1u << 0)
#define NV_RS_DEEP_VALID_THERMALS   (1u << 1)
#define NV_RS_DEEP_VALID_FAN_PWM    (1u << 2)
#define NV_RS_DEEP_VALID_DIE_INFO   (1u << 3)
#define NV_RS_DEEP_VALID_RUSD_EXTRA (1u << 4)
#define NV_RS_DEEP_VALID_PEX12V        (1u << 5)
#define NV_RS_DEEP_VALID_EXT12V        (1u << 6)
#define NV_RS_DEEP_VALID_TPC           (1u << 7)
#define NV_RS_DEEP_VALID_TOTAL         (1u << 8)
#define NV_RS_DEEP_VALID_NVVDD         (1u << 9)
#define NV_RS_DEEP_VALID_MSVDD         (1u << 10)
#define NV_RS_DEEP_VALID_INST_PWR      (1u << 11)
#define NV_RS_DEEP_VALID_VIDEO_CLK     (1u << 12)
#define NV_RS_DEEP_VALID_THERM_CORE    (1u << 13)
#define NV_RS_DEEP_VALID_THERM_HOTSPOT (1u << 14)
#define NV_RS_DEEP_VALID_THERM_MEM     (1u << 15)
#define NV_RS_DEEP_VALID_THERM_LIMITS  (1u << 16)
#define NV_RS_DEEP_VALID_HOTSPOT_MAX   (1u << 17)
#define NV_RS_DEEP_VALID_MEM_MAX       (1u << 18)
#define NV_RS_DEEP_VALID_FAN1_PWM      (1u << 19)
#define NV_RS_DEEP_VALID_DIE_GPC       (1u << 20)
#define NV_RS_DEEP_VALID_DIE_ROP       (1u << 21)
#define NV_RS_DEEP_VALID_DIE_FB        (1u << 22)

/* Layout-identical to Rust `kernel::ga10x::R620DeepTelemetry` (144 bytes, zero padding). */
struct nv_rs_deep_telemetry {
    u32 valid_mask;
    u32 total_mw;
    u32 total_ma;
    u32 total_mv;
    u32 pex12v_mw;
    u32 pex12v_ma;
    u32 pex12v_mv;
    u32 ext12v_mw;
    u32 ext12v_ma;
    u32 ext12v_mv;
    u32 nvvdd_mw;
    u32 nvvdd_ma;
    u32 nvvdd_mv;
    u32 msvdd_mw;
    u32 msvdd_ma;
    u32 msvdd_mv;
    u32 inst_power_mw;
    u32 video_clock_mhz;
    s32 core_mc;
    s32 hotspot_mc;
    s32 mem_mc;
    s32 target_mc;
    s32 slowdown_mc;
    s32 shutdown_mc;
    s32 hotspot_max_mc;
    s32 mem_max_mc;
    u32 fan0_pwm_pct;
    u32 fan1_pwm_pct;
    u32 phys_gpc_mask;
    u32 gpc_count;
    u32 tpc_count;
    u32 sm_count;
    u32 rop_count;
    u32 l2_kib;
    u32 bus_bits;
    u32 ram_type_vendor;
};

/* Optional on-demand telemetry poll callback for platform/non-GSP GPUs. */
typedef int (*nv_rs_hwmon_poll_fn)(void *cookie, struct nv_rs_hwmon_sample *out);

/* Register/unregister a standard Linux /sys/class/hwmon sensor node per GPU. */
int nv_rs_hwmon_register_dev(struct device *dev, u32 gpu_id);
int nv_rs_hwmon_register_dev_poll(struct device *dev, u32 gpu_id,
                                  nv_rs_hwmon_poll_fn poll_fn, void *cookie);
void nv_rs_hwmon_unregister_dev(struct device *dev);
int nv_rs_hwmon_register(struct pci_dev *pdev);
void nv_rs_hwmon_unregister(struct pci_dev *pdev);

/* Called from Rust 1 Hz live telemetry tick (GV100) to publish fresh readings to hwmon. */
void nv_rs_hwmon_update(u32 gpu_id,
                        u32 temp_c,
                        u32 power_mw,
                        u32 volt_uv,
                        u32 gpc_mhz,
                        u32 mem_mhz,
                        u32 gpu_util_pct,
                        u32 mem_util_pct);

/* Bitmask bits for nv_rs_hwmon_update_fan() (separate from 128-byte nv_rs_hwmon_sample). */
#define NV_RS_HWMON_FAN_VALID_PWM   (1u << 0)
#define NV_RS_HWMON_FAN_VALID_RPM   (1u << 1)

/* Explicitly invalidate the cached memory-clock channel when GV100 loses HBM verification. */
void nv_rs_hwmon_invalidate_mem_clk(u32 gpu_id);

/* The same for the core voltage, when the telemetry tick finds no valid reading. */
void nv_rs_hwmon_invalidate_volt(u32 gpu_id);

/* Update per-GPU live fan PWM (0..=255) and tachometer RPM; omitted bits clear stale readings. */
void nv_rs_hwmon_update_fan(u32 gpu_id, u32 fan_mask, u32 pwm_0_255, u32 rpm);

/* Called from Rust GSP-RM control mirroring (zero extra RPCs) to publish partial/full snapshots. */
void nv_rs_hwmon_update_sample(u32 gpu_id, const struct nv_rs_hwmon_sample *sample);

/* Update per-GPU power cap and thermal limits (non-zero arguments replace current values). */
void nv_rs_hwmon_set_limits(u32 gpu_id,
                            u32 power_cap_mw,
                            u32 temp_max_c,
                            u32 temp_crit_c);

/* Record completion of a full telemetry poll so on-demand sysfs reads observe the cooldown. */
void nv_rs_hwmon_mark_polled(u32 gpu_id);

/* Opt-in 12VHPWR/12V-2x6 per-pin & PMGR multi-rail mode (0=off, 1=allowlisted+PMGR, 2=force-probe). */
u32 nv_rs_hwmon_12vhpwr_pins(void);
u32 nv_rs_hwmon_poll_ms(void);
u8 nv_rs_hwmon_bound_pin_source(u32 gpu_id);

#endif
