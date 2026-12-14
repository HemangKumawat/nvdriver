#!/usr/bin/env python3
"""nvdriver_ctl.py — Unified GPU + System Telemetry, 12V-2x6 Safety Guard & Safe Tuner for nvidia_rs.

Designed for R620 (620.85.02) Blackwell/Ada/Ampere GPUs running the open-source Rust
nvidia_rs kernel driver. Exposes zero-RPC RUSD hwmon metrics, per-rail electrical
telemetry (12V-2x6, PCIe 12V, NVVDD, MSVDD), Core/Hotspot/GDDR7 thermals, silicon die
floorplan, Intel RAPL/MCHBAR CPU/DDR5 telemetry, NCT6798D motherboard sensors, and an
auto-reverting CUDA VRAM tuning verifier.
"""
from __future__ import annotations

import argparse
import ctypes
import fcntl
import glob
import json
import mmap
import os
import re
import struct
import sys
import time
from pathlib import Path
from typing import Any

NV_RS_PARAMS = Path("/sys/module/nvidia_rs/parameters")
MCHBAR_PHYS = 0xFEDC0000

THROTTLE_BITS = (
    (0, "gpu_idle"),
    (1, "app_clock"),
    (2, "sw_power_cap"),
    (3, "hw_slowdown"),
    (4, "sync_boost"),
    (5, "sw_thermal"),
    (6, "hw_thermal"),
    (7, "power_brake"),
    (8, "display_clock"),
    (9, "board_limit"),
    (10, "reliability"),
)

CPU_PERF_LIMIT_BITS = (
    (0, "PROCHOT"),
    (1, "THERMAL"),
    (4, "RESIDENCY"),
    (5, "RATL"),
    (6, "VR_THERM_ALERT"),
    (7, "VR_TDC"),
    (8, "ELECTRICAL_EDP"),
    (10, "PL1"),
    (11, "PL2"),
    (12, "MAX_TURBO"),
    (13, "TURBO_TRANSITION"),
    (14, "TVB"),
)

RAM_TYPES = {
    0x11: "GDDR6",
    0x12: "GDDR6X",
    0x14: "HBM3",
    0x15: "GDDR7",
    0x16: "HBM4",
}

RAM_VENDORS = {
    0x01: "Samsung",
    0x03: "Elpida",
    0x06: "SK Hynix",
    0x0F: "Micron",
}


def read_text(path: Path) -> str | None:
    try:
        return path.read_text(encoding="utf-8", errors="replace").strip()
    except OSError:
        return None


def read_int(path: Path) -> int | None:
    s = read_text(path)
    if s is None:
        return None
    try:
        return int(s, 0)
    except ValueError:
        return None


def detect_nvidia_bdf() -> str | None:
    for dev in sorted(glob.glob("/sys/bus/pci/devices/*")):
        dp = Path(dev)
        if read_text(dp / "vendor") != "0x10de":
            continue
        cls = read_text(dp / "class") or ""
        if cls.startswith("0x03"):
            return dp.name
    return None


def detect_cpu_model() -> str:
    txt = read_text(Path("/proc/cpuinfo")) or ""
    for line in txt.splitlines():
        if line.lower().startswith("model name"):
            parts = line.split(":", 1)
            if len(parts) == 2:
                return parts[1].strip()
    return "CPU"


def detect_board_name() -> str:
    return read_text(Path("/sys/class/dmi/id/board_name")) or "Motherboard"


def decode_bits(mask: int, table: tuple[tuple[int, str], ...]) -> list[str]:
    return [name for bit, name in table if mask & (1 << bit)]


def parse_kv_line(text: str | None) -> dict[str, int]:
    out: dict[str, int] = {}
    if not text:
        return out
    for tok in text.split():
        if "=" not in tok:
            continue
        k, v = tok.split("=", 1)
        try:
            out[k] = int(v, 0)
        except ValueError:
            pass
    return out


def find_hwmon(name: str) -> list[Path]:
    matches: list[Path] = []
    for p in sorted(glob.glob("/sys/class/hwmon/hwmon*")):
        hp = Path(p)
        if read_text(hp / "name") == name:
            matches.append(hp)
    return matches


def find_nvdriver_hwmon() -> Path | None:
    hits = find_hwmon("nvdriver")
    return hits[0] if hits else None


def detect_driver(pci_bdf: str | None) -> str:
    if pci_bdf:
        drv = Path(f"/sys/bus/pci/devices/{pci_bdf}/driver")
        if drv.is_symlink():
            return drv.resolve().name
    mods = read_text(Path("/proc/modules")) or ""
    if re.search(r"^nvidia_rs\b", mods, re.M):
        return "nvidia_rs"
    if re.search(r"^nvidia\b", mods, re.M):
        return "nvidia"
    return "none"


def read_module_params() -> dict[str, Any]:
    if not NV_RS_PARAMS.is_dir():
        return {}
    out: dict[str, Any] = {}
    keys = (
        "ga10x_gsp_rm",
        "gpc_clk_offset_mhz",
        "mem_clk_offset_mhz",
        "unlock_nvenc_sessions",
        "disable_cuda_p2",
        "unpriv_profiling",
        "dyn_bar1_p2p",
        "uvm_sysfs_compat",
        "live_pci_irq",
    )
    for k in keys:
        v = read_text(NV_RS_PARAMS / k)
        if v is None:
            continue
        if v in ("Y", "N"):
            out[k] = v == "Y"
        else:
            try:
                out[k] = int(v)
            except ValueError:
                out[k] = v
    return out


# ---- Live R620 GSP-RM deep telemetry fallback via /dev/nvidiactl ----

def _iowr(t: str, nr: int, size: int) -> int:
    return (3 << 30) | (size << 16) | (ord(t) << 8) | nr


class _NVOS21(ctypes.Structure):
    _fields_ = [
        ("hRoot", ctypes.c_uint32),
        ("hParent", ctypes.c_uint32),
        ("hNew", ctypes.c_uint32),
        ("hClass", ctypes.c_uint32),
        ("pAlloc", ctypes.c_uint64),
        ("sz", ctypes.c_uint32),
        ("st", ctypes.c_uint32),
    ]


class _NVOS54(ctypes.Structure):
    _fields_ = [
        ("hClient", ctypes.c_uint32),
        ("hObj", ctypes.c_uint32),
        ("cmd", ctypes.c_uint32),
        ("flags", ctypes.c_uint32),
        ("params", ctypes.c_uint64),
        ("sz", ctypes.c_uint32),
        ("st", ctypes.c_uint32),
    ]


class _NVOS00(ctypes.Structure):
    _fields_ = [
        ("hRoot", ctypes.c_uint32),
        ("hParent", ctypes.c_uint32),
        ("hOld", ctypes.c_uint32),
        ("st", ctypes.c_uint32),
    ]


def query_r620_rm_deep(include_die: bool = True) -> dict[str, Any]:
    """Read-only R620 GSP-RM fallback when kernel deep sysfs attributes are absent."""
    out: dict[str, Any] = {}
    if not (Path("/dev/nvidiactl").exists() and Path("/dev/nvidia0").exists()):
        return out
    fd = -1
    devfd = -1
    cl = 0
    try:
        fd = os.open("/dev/nvidiactl", os.O_RDWR)
        devfd = os.open("/dev/nvidia0", os.O_RDWR)

        def rm_alloc(r: int, p: int, n: int, c: int, buf: Any = None) -> _NVOS21:
            x = _NVOS21(r, p, n, c, ctypes.addressof(buf) if buf else 0, ctypes.sizeof(buf) if buf else 0, 0)
            fcntl.ioctl(fd, _iowr("F", 0x2B, ctypes.sizeof(x)), x)
            return x

        def rm_ctrl(c: int, o: int, cmd: int, buf: Any) -> int:
            x = _NVOS54(c, o, cmd, 0, ctypes.addressof(buf), ctypes.sizeof(buf), 0)
            fcntl.ioctl(fd, _iowr("F", 0x2A, ctypes.sizeof(x)), x)
            return x.st

        r0 = rm_alloc(0, 0, 0, 0)
        if r0.st != 0:
            return out
        cl = r0.hNew
        if rm_alloc(cl, cl, 0x10001, 0x80, (ctypes.c_ubyte * 32)()).st != 0:
            return out
        if rm_alloc(cl, 0x10001, 0x20001, 0x2080, (ctypes.c_ubyte * 4)()).st != 0:
            return out
        sub = 0x20001

        pmi = (ctypes.c_ubyte * 54352)()
        if rm_ctrl(cl, sub, 0x2080A612, pmi) == 0:
            raw_pmi = bytes(pmi)
            ch_mask = struct.unpack_from("<I", raw_pmi, 8)[0]
            ch_map: dict[str, int] = {}
            for ch in range(32):
                if not (ch_mask & (1 << ch)):
                    continue
                rail = raw_pmi[28 + ch * 328 + 1]
                if rail == 0xF5 and "total" not in ch_map:
                    ch_map["total"] = ch
                elif rail in (0xFF, 0xFE) and "pex12v" not in ch_map:
                    ch_map["pex12v"] = ch
                elif rail in (0xDA, 0xE2, 0xFB) and "ext12v" not in ch_map:
                    ch_map["ext12v"] = ch
                elif rail == 0x01 and "nvvdd" not in ch_map:
                    ch_map["nvvdd"] = ch
                elif rail in (0x10, 0x0D) and "msvdd" not in ch_map:
                    ch_map["msvdd"] = ch
            if ch_mask:
                pms = (ctypes.c_ubyte * 79936)()
                struct.pack_into("<II", pms, 0, 0x01, ch_mask)
                if rm_ctrl(cl, sub, 0x2080A613, pms) == 0:
                    raw_pms = bytes(pms)
                    rails: dict[str, Any] = {}
                    for name, idx in ch_map.items():
                        mw, ma, uv = struct.unpack_from("<III", raw_pms, 40 + idx * 600 + 24)
                        rails[name] = {
                            "power_w": round(mw / 1000.0, 2),
                            "current_a": round(ma / 1000.0, 3),
                            "voltage_v": round(uv / 1e6, 4),
                        }
                    if "pex12v" in rails and "ext12v" in rails:
                        dv_mv = round((rails["pex12v"]["voltage_v"] - rails["ext12v"]["voltage_v"]) * 1000.0, 1)
                        i_ext = rails["ext12v"]["current_a"]
                        r_mohm = round(dv_mv / i_ext, 2) if i_ext >= 2.0 else None
                        per_pin_a = round(i_ext / 6.0, 2)
                        rails["connector_12v2x6"] = {
                            "voltage_v": rails["ext12v"]["voltage_v"],
                            "current_a": i_ext,
                            "power_w": rails["ext12v"]["power_w"],
                            "droop_vs_pcie_mv": dv_mv,
                            "eff_loop_mohm": r_mohm,
                            "avg_a_per_pin": per_pin_a,
                            "pin_spec_pct": round((per_pin_a / 9.2) * 100.0, 1),
                        }
                    out["power_rails"] = rails

        tpi = (ctypes.c_ubyte * 1784)()
        if rm_ctrl(cl, sub, 0x2080852A, tpi) == 0:
            raw_tpi = bytes(tpi)
            pol_mask = struct.unpack_from("<I", raw_tpi, 4)[0] or struct.unpack_from("<I", raw_tpi, 8)[0]
            gpu_idx = raw_tpi[0x13] if raw_tpi[0x13] < 16 else 0
            therms: dict[str, Any] = {}
            if pol_mask:
                tpc = (ctypes.c_ubyte * 1440)()
                struct.pack_into("<II", tpc, 0, 0x01, pol_mask)
                if rm_ctrl(cl, sub, 0x2080852C, tpc) == 0:
                    raw_tpc = bytes(tpc)
                    tgt = struct.unpack_from("<i", raw_tpc, 0x24 + 0x58 * gpu_idx)[0] / 256.0
                    off_a = struct.unpack_from("<i", raw_tpc, 0x18)[0] / 256.0
                    off_b = struct.unpack_from("<i", raw_tpc, 0x1C)[0] / 256.0
                    a, b = tgt - off_a, tgt - off_b
                    therms["target_c"] = round(tgt, 1)
                    therms["slowdown_c"] = round(min(a, b), 1)
                    therms["shutdown_c"] = round(max(a, b), 1)
                tps = (ctypes.c_ubyte * 3324)()
                struct.pack_into("<II", tps, 0, 0x01, pol_mask)
                if rm_ctrl(cl, sub, 0x2080852B, tps) == 0:
                    raw_tps = bytes(tps)
                    for idx, key, lim_key in [
                        (0, "core_c", None),
                        (1, "hotspot_c", "hotspot_max_c"),
                        (4, "gddr7_mem_c", "gddr7_max_c"),
                    ]:
                        if pol_mask & (1 << idx):
                            base = 0x2FC + idx * 0xA0
                            cur = struct.unpack_from("<i", raw_tps, base + 4)[0] / 256.0
                            lim = struct.unpack_from("<i", raw_tps, base + 0x3C)[0] / 256.0
                            if -40.0 <= cur <= 150.0 and cur != 0.0:
                                therms[key] = round(cur, 2)
                            if lim_key and 30.0 <= lim <= 150.0:
                                therms[lim_key] = round(lim, 1)
                    if "core_c" in therms and "hotspot_c" in therms:
                        therms["hotspot_delta_c"] = round(therms["hotspot_c"] - therms["core_c"], 2)
            if therms:
                out["thermals"] = therms

        fci = (ctypes.c_ubyte * 1432)()
        if rm_ctrl(cl, sub, 0x2080852E, fci) == 0:
            raw_fci = bytes(fci)
            fmask = struct.unpack_from("<I", raw_fci, 4)[0] or struct.unpack_from("<I", raw_fci, 8)[0]
            if fmask:
                fcs = (ctypes.c_ubyte * 844)()
                struct.pack_into("<II", fcs, 0, 0x01, fmask)
                if rm_ctrl(cl, sub, 0x2080852F, fcs) == 0:
                    raw_fcs = bytes(fcs)
                    pwms = []
                    for i in range(4):
                        if fmask & (1 << i):
                            fxp = struct.unpack_from("<I", raw_fcs, 0x0C + i * 0x34 + 0x0C)[0]
                            if fxp <= 0x10000:
                                pwms.append(min(100, (fxp * 100 + 32768) >> 16))
                    if pwms:
                        out["fan_pwm_pct"] = pwms

        if include_die:
            die: dict[str, Any] = {}
            gm = (ctypes.c_ubyte * 8)()
            if rm_ctrl(cl, sub, 0x20801232, gm) == 0:
                gpc_mask = struct.unpack_from("<I", bytes(gm), 4)[0]
                if gpc_mask:
                    die["phys_gpc_mask"] = f"0x{gpc_mask:x}"
                    die["gpcs"] = bin(gpc_mask).count("1")
                    tpcs = 0
                    for g in range(16):
                        if gpc_mask & (1 << g):
                            tb = (ctypes.c_ubyte * 24)()
                            struct.pack_into("<I", tb, 16, g)
                            if rm_ctrl(cl, sub, 0x2080122B, tb) == 0:
                                tpcs += bin(struct.unpack_from("<I", bytes(tb), 20)[0]).count("1")
                    die["tpcs"] = tpcs
                    die["sms"] = tpcs * 2
                    die["cuda_cores"] = tpcs * 256
            rop = (ctypes.c_ubyte * 12)()
            if rm_ctrl(cl, sub, 0x20801213, rop) == 0:
                die["rops"] = struct.unpack_from("<I", bytes(rop), 8)[0]
            fb = (ctypes.c_ubyte * 1028)()
            struct.pack_into("<I", fb, 0, 4)
            for idx, key_id in enumerate((0x0B, 0x0D, 0x1B, 0x1C)):
                struct.pack_into("<I", fb, 4 + idx * 8, key_id)
            if rm_ctrl(cl, sub, 0x20801303, fb) == 0:
                raw_fb = bytes(fb)
                die["bus_bits"] = struct.unpack_from("<I", raw_fb, 8)[0]
                rt = struct.unpack_from("<I", raw_fb, 16)[0]
                die["ram_type"] = RAM_TYPES.get(rt, f"0x{rt:x}")
                die["l2_mib"] = round(struct.unpack_from("<I", raw_fb, 24)[0] / (1024 * 1024), 1)
                rv = struct.unpack_from("<I", raw_fb, 32)[0]
                die["ram_vendor"] = RAM_VENDORS.get(rv, f"0x{rv:x}")
            if die:
                out["die_info"] = die
    except OSError:
        pass
    finally:
        if cl and fd >= 0:
            try:
                fp = _NVOS00(cl, cl, cl, 0)
                fcntl.ioctl(fd, _iowr("F", 0x29, ctypes.sizeof(fp)), fp)
            except OSError:
                pass
        if devfd >= 0:
            os.close(devfd)
        if fd >= 0:
            os.close(fd)
    return out


def read_kernel_deep_sysfs(hw: Path) -> dict[str, Any]:
    out: dict[str, Any] = {}
    pr = parse_kv_line(read_text(hw / "power_rails"))
    if pr:
        rails: dict[str, Any] = {}
        for k in ("total", "pex12v", "ext12v", "nvvdd", "msvdd"):
            if f"{k}_mv" in pr or f"{k}_mw" in pr:
                rails[k] = {
                    "power_w": round(pr.get(f"{k}_mw", 0) / 1000.0, 2),
                    "current_a": round(pr.get(f"{k}_ma", 0) / 1000.0, 3),
                    "voltage_v": round(pr.get(f"{k}_mv", 0) / 1000.0, 3),
                }
        if "pex12v" in rails and "ext12v" in rails:
            i_ext = rails["ext12v"]["current_a"]
            dv_mv = float(pr.get("dv_mv", 0))
            per_pin_a = round(i_ext / 6.0, 2)
            rails["connector_12v2x6"] = {
                "voltage_v": rails["ext12v"]["voltage_v"],
                "current_a": i_ext,
                "power_w": rails["ext12v"]["power_w"],
                "droop_vs_pcie_mv": dv_mv,
                "eff_loop_mohm": round(dv_mv / i_ext, 2) if i_ext >= 2.0 else None,
                "avg_a_per_pin": per_pin_a,
                "pin_spec_pct": round((per_pin_a / 9.2) * 100.0, 1),
            }
        if pr.get("inst_mw"):
            rails["inst_power_w"] = round(pr["inst_mw"] / 1000.0, 2)
        out["power_rails"] = rails
    th = parse_kv_line(read_text(hw / "thermals"))
    if th:
        therms: dict[str, Any] = {}
        for src, dst in (
            ("core_mc", "core_c"), ("hotspot_mc", "hotspot_c"), ("mem_mc", "gddr7_mem_c"),
            ("target_mc", "target_c"), ("slowdown_mc", "slowdown_c"), ("shutdown_mc", "shutdown_c"),
            ("hotspot_max_mc", "hotspot_max_c"), ("mem_max_mc", "gddr7_max_c"),
        ):
            if th.get(src):
                therms[dst] = round(th[src] / 1000.0, 2)
        if "core_c" in therms and "hotspot_c" in therms:
            therms["hotspot_delta_c"] = round(therms["hotspot_c"] - therms["core_c"], 2)
        out["thermals"] = therms
    fpwm = read_text(hw / "fan_pwm_pct")
    if fpwm:
        out["fan_pwm_pct"] = [int(x) for x in fpwm.split() if x.isdigit()]
    di = parse_kv_line(read_text(hw / "die_info"))
    if di:
        out["die_info"] = {
            "phys_gpc_mask": f"0x{di.get('phys_gpc_mask', 0):x}",
            "gpcs": di.get("gpcs"),
            "tpcs": di.get("tpcs"),
            "sms": di.get("sms"),
            "cuda_cores": di.get("cuda_cores"),
            "rops": di.get("rops"),
            "l2_mib": round(di.get("l2_kib", 0) / 1024.0, 1),
            "bus_bits": di.get("bus_bits"),
            "ram_type": RAM_TYPES.get(di.get("ram_type", 0), str(di.get("ram_type"))),
            "ram_vendor": RAM_VENDORS.get(di.get("ram_vendor", 0), str(di.get("ram_vendor"))),
            "video_clock_mhz": di.get("video_mhz"),
        }
    return out


def get_status(deep: bool = True) -> dict[str, Any]:
    pci_bdf = detect_nvidia_bdf()
    driver = detect_driver(pci_bdf)
    hw = find_nvdriver_hwmon()
    status: dict[str, Any] = {
        "timestamp": round(time.time(), 3),
        "pci_bdf": pci_bdf,
        "driver": driver,
        "hwmon_path": str(hw) if hw else None,
        "dev_nodes": {
            "nvidia0": Path("/dev/nvidia0").exists(),
            "nvidiactl": Path("/dev/nvidiactl").exists(),
            "nvidia_uvm": Path("/dev/nvidia-uvm").exists(),
            "nvidia_modeset": Path("/dev/nvidia-modeset").exists(),
            "renderD128": Path("/dev/dri/renderD128").exists(),
        },
        "sensors": {},
        "llm_health": {},
        "params": read_module_params(),
    }
    if hw is not None:
        t_mc = read_int(hw / "temp1_input")
        p_uw = read_int(hw / "power1_average")
        cap_uw = read_int(hw / "power1_cap")
        volt_mv = read_int(hw / "in0_input")
        tr_val = read_int(hw / "throttle_reasons")
        fan_raw = read_text(hw / "fan_rpm")
        fans = [int(x) for x in fan_raw.split() if x.isdigit()] if fan_raw else []
        ecc = parse_kv_line(read_text(hw / "ecc_errors"))
        pcie = parse_kv_line(read_text(hw / "pcie_errors"))
        gsp = parse_kv_line(read_text(hw / "gsp_health"))
        status["sensors"] = {
            "temp_c": round(t_mc / 1000.0, 2) if t_mc is not None else None,
            "power_w": round(p_uw / 1_000_000.0, 2) if p_uw is not None else None,
            "power_cap_w": round(cap_uw / 1_000_000.0, 2) if cap_uw is not None else None,
            "core_volt_v": round(volt_mv / 1000.0, 3) if volt_mv is not None else None,
            "gpc_clock_mhz": read_int(hw / "gpc_clock_mhz"),
            "mem_clock_mhz": read_int(hw / "mem_clock_mhz"),
            "gpu_util_pct": read_int(hw / "gpu_util_pct"),
            "mem_util_pct": read_int(hw / "mem_util_pct"),
            "nvenc_util_pct": read_int(hw / "nvenc_util_pct"),
            "nvdec_util_pct": read_int(hw / "nvdec_util_pct"),
            "pstate": read_text(hw / "pstate"),
            "fan_rpm": fans,
            "throttle_mask": f"0x{tr_val:x}" if tr_val is not None else None,
            "throttle_reasons": decode_bits(tr_val, THROTTLE_BITS) if tr_val is not None else [],
        }
        vtot = gsp.get("vram_total", 0)
        vfree = gsp.get("vram_free", 0)
        status["llm_health"] = {
            "gsp_running": bool(gsp.get("running", 0)),
            "gmc_mode": bool(gsp.get("gmc", 0)),
            "rusd_linked": bool(gsp.get("rusd", 0)),
            "in_lockdown": bool(gsp.get("lockdown", 0)),
            "gsp_init_ms": gsp.get("init_ms"),
            "rpc_ok": gsp.get("rpc_ok", 0),
            "rpc_err": gsp.get("rpc_err", 0),
            "xids": gsp.get("xids", 0),
            "last_xid": gsp.get("last_xid", 0),
            "vram_total_mib": vtot // (1024 * 1024) if vtot else None,
            "vram_free_mib": vfree // (1024 * 1024) if vtot else None,
            "vram_used_mib": (vtot - vfree) // (1024 * 1024) if vtot else None,
            "bar1_mib": gsp.get("bar1", 0) // (1024 * 1024) if gsp.get("bar1") else None,
            "clk_bounds_mhz": {
                "gpc_min": gsp.get("gpc_min_mhz"),
                "gpc_max": gsp.get("gpc_max_mhz"),
                "mem_min": gsp.get("mem_min_mhz"),
                "mem_max": gsp.get("mem_max_mhz"),
            },
            "ecc": {"corrected": ecc.get("corrected", 0), "uncorrected": ecc.get("uncorrected", 0)},
            "pcie": {
                "gen": pcie.get("gen"),
                "corr_errors": pcie.get("corr", 0),
                "fatal_errors": pcie.get("fatal", 0),
            },
        }
        if deep:
            kd = read_kernel_deep_sysfs(hw)
            if not kd.get("power_rails") or not kd.get("thermals"):
                rm = query_r620_rm_deep(include_die=not bool(kd.get("die_info")))
                for k, v in rm.items():
                    kd.setdefault(k, v)
            status["deep"] = kd
            if status["sensors"].get("core_volt_v") is None:
                nv = kd.get("power_rails", {}).get("nvvdd", {}).get("voltage_v")
                if nv is not None:
                    status["sensors"]["core_volt_v"] = nv
    return status


# ---- CPU, Memory (DDR5 MCHBAR + SPD5118), Motherboard (NCT6798), and NVMe Telemetry ----

def _rdmsr(cpu: int, reg: int) -> int | None:
    try:
        with open(f"/dev/cpu/{cpu}/msr", "rb") as f:
            f.seek(reg)
            return struct.unpack("<Q", f.read(8))[0]
    except OSError:
        return None


def _read_mchbar_words(offsets: list[int]) -> dict[int, int]:
    out: dict[int, int] = {}
    if not offsets:
        return out
    span = ((max(offsets) + 8 + 0xFFF) // 0x1000) * 0x1000
    try:
        fd = os.open("/dev/mem", os.O_RDONLY)
        try:
            mm = mmap.mmap(fd, span, mmap.MAP_SHARED, mmap.PROT_READ, offset=MCHBAR_PHYS)
            try:
                for off in offsets:
                    out[off] = struct.unpack_from("<I", mm, off)[0]
            finally:
                mm.close()
        finally:
            os.close(fd)
    except OSError:
        pass
    return out


def set_cpu_mmio_pl1(watts: float) -> dict[str, Any]:
    if not (65.0 <= watts <= 253.0):
        raise ValueError(f"MMIO PL1 {watts} W outside safe [65, 253] W bounds")
    unit = _rdmsr(0, 0x606)
    p_unit = 1.0 / (1 << (unit & 0xF)) if unit is not None else 0.125
    fd = os.open("/dev/mem", os.O_RDWR)
    try:
        mm = mmap.mmap(fd, 0x10000, mmap.MAP_SHARED, mmap.PROT_READ | mmap.PROT_WRITE, offset=MCHBAR_PHYS)
        try:
            before = struct.unpack_from("<Q", mm, 0x59A0)[0]
            if before & (1 << 63):
                raise RuntimeError("MCHBAR+0x59A0 MMIO RAPL register is hardware-locked")
            raw_pl1 = int(round(watts / p_unit)) & 0x7FFF
            updated = (before & ~0x7FFF) | raw_pl1
            struct.pack_into("<Q", mm, 0x59A0, updated)
            after = struct.unpack_from("<Q", mm, 0x59A0)[0]
        finally:
            mm.close()
    finally:
        os.close(fd)
    return {
        "ok": True,
        "before_pl1_w": round((before & 0x7FFF) * p_unit, 1),
        "after_pl1_w": round((after & 0x7FFF) * p_unit, 1),
        "pl2_w": round(((after >> 32) & 0x7FFF) * p_unit, 1),
        "locked": bool(after & (1 << 63)),
    }


def get_cpu_telemetry() -> dict[str, Any]:
    cpu: dict[str, Any] = {"model": detect_cpu_model()}
    pkg_e_path = Path("/sys/class/powercap/intel-rapl:0/energy_uj")
    core_e_path = Path("/sys/class/powercap/intel-rapl:0:0/energy_uj")
    e0, c0 = read_int(pkg_e_path), read_int(core_e_path)
    t0 = time.monotonic()
    if e0 is not None:
        time.sleep(0.2)
        e1, c1 = read_int(pkg_e_path), read_int(core_e_path)
        dt = max(time.monotonic() - t0, 1e-3)
        if e1 is not None and e1 >= e0:
            cpu["pkg_power_w"] = round((e1 - e0) / 1e6 / dt, 2)
        if c0 is not None and c1 is not None and c1 >= c0:
            cpu["core_power_w"] = round((c1 - c0) / 1e6 / dt, 2)

    unit = _rdmsr(0, 0x606)
    p_unit = 1.0 / (1 << (unit & 0xF)) if unit is not None else 0.125
    msr_pl = _rdmsr(0, 0x610)
    if msr_pl is not None:
        cpu["msr_pl1_w"] = round((msr_pl & 0x7FFF) * p_unit, 1)
        cpu["msr_pl2_w"] = round(((msr_pl >> 32) & 0x7FFF) * p_unit, 1)
    mch = _read_mchbar_words([0x59A0, 0x59A4])
    if 0x59A0 in mch and 0x59A4 in mch:
        q = mch[0x59A0] | (mch[0x59A4] << 32)
        cpu["mmio_pl1_w"] = round((q & 0x7FFF) * p_unit, 1)
        cpu["mmio_pl2_w"] = round(((q >> 32) & 0x7FFF) * p_unit, 1)
        cpu["mmio_pl_locked"] = bool(q & (1 << 63))

    r64f = _rdmsr(0, 0x64F)
    if r64f is not None:
        cpu["throttle_active"] = decode_bits(r64f & 0xFFFF, CPU_PERF_LIMIT_BITS)
        cpu["throttle_logged"] = decode_bits((r64f >> 16) & 0xFFFF, CPU_PERF_LIMIT_BITS)
    r1b1 = _rdmsr(0, 0x1B1)
    if r1b1 is not None:
        cpu["prochot_active"] = bool(r1b1 & 1)

    unc_cur = read_int(Path("/sys/devices/system/cpu/intel_uncore_frequency/package_00_die_00/current_freq_khz"))
    if unc_cur is not None:
        cpu["uncore_mhz"] = unc_cur // 1000
    cpu["scx_ops"] = read_text(Path("/sys/kernel/sched_ext/root/ops")) or "eevdf"
    cpu["cpuidle_governor"] = read_text(Path("/sys/devices/system/cpu/cpuidle/current_governor"))

    ct = find_hwmon("coretemp")
    if ct:
        h = ct[0]
        core_temps: dict[str, float] = {}
        for lbl_p in sorted(h.glob("temp*_label")):
            idx = lbl_p.name.replace("temp", "").replace("_label", "")
            val = read_int(h / f"temp{idx}_input")
            lbl = read_text(lbl_p)
            if lbl and val is not None:
                c = round(val / 1000.0, 1)
                if lbl.startswith("Package"):
                    cpu["pkg_temp_c"] = c
                else:
                    core_temps[lbl] = c
        if core_temps:
            cpu["max_core_temp_c"] = max(core_temps.values())
            cpu["core_temps_c"] = core_temps
    return cpu


def get_memory_telemetry() -> dict[str, Any]:
    mem: dict[str, Any] = {}
    mch = _read_mchbar_words([0x5E00, 0xE000, 0xE004, 0xE008, 0xE070, 0xE43C])
    if 0x5E00 in mch and mch[0x5E00] not in (0, 0xFFFFFFFF):
        ratio = mch[0x5E00] & 0xFF
        gear = 2 if (mch[0x5E00] & (1 << 8)) else 1
        mem["speed_mts"] = ratio * 200
        mem["gear"] = gear
    if 0xE000 in mch and 0xE004 in mch and 0xE070 in mch:
        e0, e4, e8, e70 = mch[0xE000], mch[0xE004], mch.get(0xE008, 0), mch[0xE070]
        e43c = mch.get(0xE43C, 0)
        t_rp = e0 & 0x7F
        t_rcd = (e0 >> 24) & 0x7F
        t_ras = (e4 >> 18) & 0x7F
        t_rc = e4 & 0xFF
        t_cl = (e70 >> 16) & 0xFF
        t_cwl = (e70 >> 24) & 0xFF
        t_faw = e8 & 0xFF
        t_refi_ddr = (e43c & 0xFFFF) * 2
        if t_cl > 0:
            mem["timings"] = {
                "tCL": t_cl,
                "tRCD": t_rcd,
                "tRP": t_rp,
                "tRAS": t_ras,
                "tRC": t_rc,
                "tCWL": t_cwl,
                "tFAW": t_faw,
                "tREFI_cycles": t_refi_ddr,
            }
    dimms: list[dict[str, Any]] = []
    for h in find_hwmon("spd5118"):
        t = read_int(h / "temp1_input")
        hi = read_int(h / "temp1_max")
        dev = (h / "device").resolve().name if (h / "device").is_symlink() else h.name
        if t is not None:
            dimms.append({
                "slot": dev,
                "temp_c": round(t / 1000.0, 2),
                "high_c": round(hi / 1000.0, 1) if hi else 55.0,
            })
    if dimms:
        mem["dimm_temps"] = dimms
        mem["max_dimm_temp_c"] = max(d["temp_c"] for d in dimms)
    mem["thp_enabled"] = read_text(Path("/sys/kernel/mm/transparent_hugepage/enabled"))
    mem["thp_defrag"] = read_text(Path("/sys/kernel/mm/transparent_hugepage/defrag"))
    return mem


def get_motherboard_telemetry() -> dict[str, Any]:
    mb: dict[str, Any] = {"board": detect_board_name()}
    hits = find_hwmon("nct6798") or find_hwmon("nct6775")
    if not hits:
        return mb
    h = hits[0]
    in0 = read_int(h / "in0_input")
    in1 = read_int(h / "in1_input")
    in3 = read_int(h / "in3_input")
    in4 = read_int(h / "in4_input")
    in10 = read_int(h / "in10_input")
    mb["rails_v"] = {
        "vcore": round(in0 / 1000.0, 3) if in0 is not None else None,
        "v5": round((in1 * 5) / 1000.0, 3) if in1 is not None else None,
        "v3_3": round(in3 / 1000.0, 3) if in3 is not None else None,
        "v12": round((in4 * 12) / 1000.0, 3) if in4 is not None else None,
        "ddr5_vdd": round(in10 / 1000.0, 3) if in10 is not None else None,
    }
    mb["fans_rpm"] = {
        "cha_fan": read_int(h / "fan1_input"),
        "cpu_fan": read_int(h / "fan2_input"),
        "aio_pump": read_int(h / "fan6_input"),
    }
    t_map = {
        "motherboard_c": "temp1_input",
        "cpu_socket_c": "temp2_input",
        "vrm_aux_c": "temp3_input",
        "pch_c": "temp11_input",
    }
    mb["temps_c"] = {}
    for k, fn in t_map.items():
        v = read_int(h / fn)
        if v is not None:
            mb["temps_c"][k] = round(v / 1000.0, 1)
    return mb


def get_nvme_telemetry() -> list[dict[str, Any]]:
    drives: list[dict[str, Any]] = []
    for h in find_hwmon("nvme"):
        dev_dir = (h / "device").resolve() if (h / "device").is_symlink() else h
        model = read_text(dev_dir / "model") or dev_dir.name
        bdf = read_text(dev_dir / "address") or ""
        t1 = read_int(h / "temp1_input")
        t2 = read_int(h / "temp2_input")
        t3 = read_int(h / "temp3_input")
        blk_name = dev_dir.name + "n1"
        sched = read_text(Path(f"/sys/block/{blk_name}/queue/scheduler"))
        drives.append({
            "dev": blk_name,
            "bdf": bdf,
            "model": model,
            "scheduler": sched,
            "composite_c": round(t1 / 1000.0, 1) if t1 is not None else None,
            "sensor1_c": round(t2 / 1000.0, 1) if t2 is not None else None,
            "sensor2_c": round(t3 / 1000.0, 1) if t3 is not None else None,
        })
    return drives


def get_system_snapshot() -> dict[str, Any]:
    return {
        "timestamp": round(time.time(), 3),
        "gpu": get_status(deep=True),
        "cpu": get_cpu_telemetry(),
        "memory": get_memory_telemetry(),
        "motherboard": get_motherboard_telemetry(),
        "nvme": get_nvme_telemetry(),
    }


def evaluate_guard(snap: dict[str, Any]) -> dict[str, Any]:
    """Evaluate 12V-2x6 electrical melt, thermal, and fault safety tripwires."""
    warnings: list[str] = []
    criticals: list[str] = []

    gpu = snap.get("gpu", {})
    s = gpu.get("sensors", {})
    h = gpu.get("llm_health", {})
    deep = gpu.get("deep", {})
    conn = deep.get("power_rails", {}).get("connector_12v2x6", {})
    th = deep.get("thermals", {})

    v_ext = conn.get("voltage_v")
    i_ext = conn.get("current_a", 0.0)
    dv_mv = conn.get("droop_vs_pcie_mv")
    r_mohm = conn.get("eff_loop_mohm")
    if v_ext is not None and v_ext > 0:
        if v_ext < 11.40:
            criticals.append(f"12V-2x6 voltage droop critical: {v_ext:.3f}V < 11.40V")
        elif v_ext < 11.55:
            warnings.append(f"12V-2x6 voltage low: {v_ext:.3f}V < 11.55V")
    if dv_mv is not None and i_ext >= 8.0:
        if dv_mv >= 350.0:
            criticals.append(f"12V-2x6 droop vs PCIe critical: {dv_mv:.1f}mV at {i_ext:.1f}A")
        elif dv_mv >= 250.0:
            warnings.append(f"12V-2x6 droop vs PCIe elevated: {dv_mv:.1f}mV at {i_ext:.1f}A")
    if r_mohm is not None and i_ext >= 8.0:
        if r_mohm >= 18.0:
            criticals.append(f"12V-2x6 loop resistance spike: {r_mohm:.2f} mOhm >= 18 mOhm (check plug seating!)")
        elif r_mohm >= 14.0:
            warnings.append(f"12V-2x6 loop resistance elevated: {r_mohm:.2f} mOhm >= 14 mOhm")
    if i_ext >= 26.5:
        criticals.append(f"12V-2x6 overcurrent: {i_ext:.2f}A >= 26.5A")

    tc = s.get("temp_c")
    if tc is not None:
        if tc >= 88.0:
            criticals.append(f"GPU core temp critical: {tc:.1f}C >= 88C")
        elif tc >= 83.0:
            warnings.append(f"GPU core temp high: {tc:.1f}C >= 83C")
    hot = th.get("hotspot_c")
    if hot is not None:
        if hot >= 102.0:
            criticals.append(f"GPU hotspot critical: {hot:.1f}C >= 102C")
        elif hot >= 95.0:
            warnings.append(f"GPU hotspot high: {hot:.1f}C >= 95C")
    hdelta = th.get("hotspot_delta_c")
    if hdelta is not None and hdelta >= 22.0:
        warnings.append(f"GPU hotspot-core delta high: +{hdelta:.1f}C (check TIM contact)")
    gmem = th.get("gddr7_mem_c")
    if gmem is not None:
        if gmem >= 100.0:
            criticals.append(f"GDDR7 memory temp critical: {gmem:.1f}C >= 100C")
        elif gmem >= 92.0:
            warnings.append(f"GDDR7 memory temp high: {gmem:.1f}C >= 92C")
    if h.get("xids", 0) > 0:
        criticals.append(f"GPU Xid fault detected: count={h['xids']} last={h.get('last_xid')}")
    if h.get("rpc_err", 0) > 0:
        criticals.append(f"GPU GSP RPC errors: {h['rpc_err']}")
    if h.get("ecc", {}).get("uncorrected", 0) > 0:
        criticals.append(f"GPU uncorrected ECC: {h['ecc']['uncorrected']}")
    if h.get("pcie", {}).get("fatal_errors", 0) > 0:
        criticals.append(f"GPU PCIe fatal errors: {h['pcie']['fatal_errors']}")

    cpu = snap.get("cpu", {})
    if cpu.get("pkg_temp_c") is not None:
        if cpu["pkg_temp_c"] >= 96.0:
            criticals.append(f"CPU package temp critical: {cpu['pkg_temp_c']:.1f}C")
        elif cpu["pkg_temp_c"] >= 90.0:
            warnings.append(f"CPU package temp high: {cpu['pkg_temp_c']:.1f}C")
    if cpu.get("mmio_pl1_w") is not None and cpu["mmio_pl1_w"] < 150.0:
        warnings.append(f"CPU hidden MMIO PL1 throttled at {cpu['mmio_pl1_w']:.1f}W")
    mb = snap.get("motherboard", {})
    v12_mb = mb.get("rails_v", {}).get("v12")
    if v12_mb is not None and not (11.40 <= v12_mb <= 12.60):
        criticals.append(f"Motherboard +12V out of ATX spec: {v12_mb:.3f}V")
    mem = snap.get("memory", {})
    for d in mem.get("dimm_temps", []):
        if d["temp_c"] >= 70.0:
            criticals.append(f"DDR5 DIMM {d['slot']} temp critical: {d['temp_c']:.1f}C")
        elif d["temp_c"] >= d.get("high_c", 55.0):
            warnings.append(f"DDR5 DIMM {d['slot']} warm: {d['temp_c']:.1f}C >= {d.get('high_c', 55.0):.0f}C")
    for drv in snap.get("nvme", []):
        for label, key, w_thr, c_thr in (
            ("composite", "composite_c", 70.0, 82.0),
            ("controller", "sensor1_c", 78.0, 86.0),
        ):
            val = drv.get(key)
            if val is not None:
                if val >= c_thr:
                    criticals.append(f"NVMe {drv['dev']} ({drv['model']}) {label} critical: {val:.1f}C")
                elif val >= w_thr:
                    warnings.append(f"NVMe {drv['dev']} ({drv['model']}) {label} warm: {val:.1f}C")

    return {
        "ok": len(criticals) == 0,
        "status": "CRITICAL" if criticals else ("WARN" if warnings else "OK"),
        "criticals": criticals,
        "warnings": warnings,
        "connector_12v2x6": conn,
        "gpu_thermals": th,
    }


def probe_cuda_quick() -> tuple[bool, str]:
    try:
        lib = ctypes.CDLL("libcuda.so.1")
    except OSError as exc:
        return False, f"dlopen libcuda.so.1 failed: {exc}"
    rc = lib.cuInit(ctypes.c_uint(0))
    if rc != 0:
        return False, f"cuInit(0) returned {rc}"
    cnt = ctypes.c_int(0)
    rc = lib.cuDeviceGetCount(ctypes.byref(cnt))
    if rc != 0 or cnt.value < 1:
        return False, f"cuDeviceGetCount rc={rc} count={cnt.value}"
    return True, f"ok (devices={cnt.value})"


def evaluate_health(st: dict[str, Any], max_temp_c: float = 83.0, check_cuda: bool = False) -> dict[str, Any]:
    reasons: list[str] = []
    if st["driver"] != "nvidia_rs":
        reasons.append(f"driver={st['driver']} (expected nvidia_rs)")
    nodes = st["dev_nodes"]
    for req in ("nvidia0", "nvidiactl", "nvidia_uvm"):
        if not nodes.get(req):
            reasons.append(f"missing /dev/{req.replace('_', '-')}")
    s = st.get("sensors", {})
    temp_c = s.get("temp_c")
    if temp_c is None:
        reasons.append("temperature unavailable")
    elif temp_c >= max_temp_c:
        reasons.append(f"overtemp {temp_c:.1f}C >= {max_temp_c:.1f}C")
    h = st.get("llm_health", {})
    if not h.get("gsp_running"):
        reasons.append("gsp_not_running")
    if not h.get("rusd_linked"):
        reasons.append("rusd_not_linked")
    if h.get("in_lockdown"):
        reasons.append("gsp_in_lockdown")
    if h.get("xids", 0) > 0:
        reasons.append(f"xids={h['xids']} (last={h.get('last_xid')})")
    if h.get("rpc_err", 0) > 0:
        reasons.append(f"rpc_err={h['rpc_err']}")
    if h.get("ecc", {}).get("uncorrected", 0) > 0:
        reasons.append(f"ecc_uncorrected={h['ecc']['uncorrected']}")
    if h.get("pcie", {}).get("fatal_errors", 0) > 0:
        reasons.append(f"pcie_fatal_errors={h['pcie']['fatal_errors']}")
    cuda_info = None
    if check_cuda:
        ok_cuda, msg = probe_cuda_quick()
        cuda_info = {"ok": ok_cuda, "detail": msg}
        if not ok_cuda:
            reasons.append(f"cuda_failed: {msg}")
    return {
        "ok": len(reasons) == 0,
        "driver": st["driver"],
        "reasons": reasons,
        "cuda": cuda_info,
        "temp_c": temp_c,
        "power_w": s.get("power_w"),
        "power_cap_w": s.get("power_cap_w"),
        "gpc_clock_mhz": s.get("gpc_clock_mhz"),
        "mem_clock_mhz": s.get("mem_clock_mhz"),
        "pstate": s.get("pstate"),
        "llm_health": h,
    }


def list_consumers() -> dict[str, Any]:
    procs: list[dict[str, Any]] = []
    my_pid = os.getpid()
    for pid_str in os.listdir("/proc"):
        if not pid_str.isdigit():
            continue
        pid = int(pid_str)
        if pid == my_pid:
            continue
        fd_dir = Path(f"/proc/{pid}/fd")
        try:
            fds = os.listdir(fd_dir)
        except OSError:
            continue
        matched: set[str] = set()
        for fd in fds:
            try:
                target = os.readlink(fd_dir / fd)
            except OSError:
                continue
            if target.startswith("/dev/nvidia") or target.startswith("/dev/dri/"):
                matched.add(target)
        if matched:
            comm = read_text(Path(f"/proc/{pid}/comm")) or "?"
            raw_cmd = read_text(Path(f"/proc/{pid}/cmdline")) or ""
            cmdline = " ".join(x for x in raw_cmd.split("\x00") if x)[:160]
            procs.append({"pid": pid, "comm": comm, "cmdline": cmdline, "devices": sorted(matched)})
    return {"processes": procs}


def run_cuda_vram_stress(
    seconds: float,
    hw: Path | None,
    max_temp_c: float,
    base_ecc_corr: int,
    base_ecc_uncorr: int,
    base_xids: int,
) -> dict[str, Any]:
    lib = ctypes.CDLL("libcuda.so.1")
    lib.cuInit.argtypes = [ctypes.c_uint]
    lib.cuDeviceGet.argtypes = [ctypes.POINTER(ctypes.c_int), ctypes.c_int]
    lib.cuCtxCreate_v2.argtypes = [ctypes.POINTER(ctypes.c_void_p), ctypes.c_uint, ctypes.c_int]
    lib.cuCtxDestroy_v2.argtypes = [ctypes.c_void_p]
    lib.cuMemAlloc_v2.argtypes = [ctypes.POINTER(ctypes.c_uint64), ctypes.c_size_t]
    lib.cuMemFree_v2.argtypes = [ctypes.c_uint64]
    lib.cuMemsetD32_v2.argtypes = [ctypes.c_uint64, ctypes.c_uint, ctypes.c_size_t]
    lib.cuMemcpyDtoD_v2.argtypes = [ctypes.c_uint64, ctypes.c_uint64, ctypes.c_size_t]
    lib.cuMemcpyDtoH_v2.argtypes = [ctypes.c_void_p, ctypes.c_uint64, ctypes.c_size_t]
    lib.cuCtxSynchronize.argtypes = []

    def chk(rc: int, what: str) -> None:
        if rc != 0:
            raise RuntimeError(f"CUDA {what} failed with CUresult={rc}")

    buf_bytes = 64 * 1024 * 1024
    words = buf_bytes // 4
    chk(lib.cuInit(0), "cuInit")
    dev = ctypes.c_int(0)
    chk(lib.cuDeviceGet(ctypes.byref(dev), 0), "cuDeviceGet")
    ctx = ctypes.c_void_p()
    chk(lib.cuCtxCreate_v2(ctypes.byref(ctx), 0, dev.value), "cuCtxCreate")
    da, db = ctypes.c_uint64(0), ctypes.c_uint64(0)
    try:
        chk(lib.cuMemAlloc_v2(ctypes.byref(da), buf_bytes), "cuMemAlloc A")
        chk(lib.cuMemAlloc_v2(ctypes.byref(db), buf_bytes), "cuMemAlloc B")
        sample_host = (ctypes.c_uint32 * 4096)()
        t_start = time.monotonic()
        deadline = t_start + seconds
        iters = 0
        total_copied_bytes = 0
        peak_temp_c = 0.0
        peak_power_w = 0.0
        peak_gpc_mhz = 0
        peak_mem_mhz = 0
        bw_samples: list[float] = []
        abort_reason: str | None = None

        while time.monotonic() < deadline:
            pattern = 0xA55A0000 ^ (iters & 0xFFFF)
            chk(lib.cuMemsetD32_v2(da.value, pattern, words), "cuMemsetD32")
            chk(lib.cuCtxSynchronize(), "cuCtxSynchronize(fill)")
            t0 = time.monotonic()
            for _ in range(16):
                chk(lib.cuMemcpyDtoD_v2(db.value, da.value, buf_bytes), "cuMemcpyDtoD(A->B)")
                chk(lib.cuMemcpyDtoD_v2(da.value, db.value, buf_bytes), "cuMemcpyDtoD(B->A)")
            chk(lib.cuCtxSynchronize(), "cuCtxSynchronize(copy)")
            dt = max(time.monotonic() - t0, 1e-6)
            moved = 32 * buf_bytes * 2
            bw_samples.append((moved / 1e9) / dt)
            total_copied_bytes += moved
            for off in (0, buf_bytes - 16384):
                chk(lib.cuMemcpyDtoH_v2(sample_host, db.value + off, 16384), "cuMemcpyDtoH")
                if any(v != pattern for v in sample_host):
                    abort_reason = f"vram_data_mismatch at iter={iters} off=0x{off:x}"
                    break
            if abort_reason:
                break
            iters += 1
            if hw is not None:
                t_mc = read_int(hw / "temp1_input")
                p_uw = read_int(hw / "power1_average")
                peak_gpc_mhz = max(peak_gpc_mhz, read_int(hw / "gpc_clock_mhz") or 0)
                peak_mem_mhz = max(peak_mem_mhz, read_int(hw / "mem_clock_mhz") or 0)
                if t_mc is not None:
                    tc = t_mc / 1000.0
                    peak_temp_c = max(peak_temp_c, tc)
                    if tc >= max_temp_c:
                        abort_reason = f"thermal_limit {tc:.1f}C >= {max_temp_c:.1f}C"
                        break
                if p_uw is not None:
                    peak_power_w = max(peak_power_w, p_uw / 1_000_000.0)
                ecc = parse_kv_line(read_text(hw / "ecc_errors"))
                gsp = parse_kv_line(read_text(hw / "gsp_health"))
                if ecc.get("uncorrected", 0) > base_ecc_uncorr:
                    abort_reason = f"ecc_uncorrected_increment (+{ecc['uncorrected'] - base_ecc_uncorr})"
                    break
                if ecc.get("corrected", 0) - base_ecc_corr > 10:
                    abort_reason = f"ecc_corrected_spike (+{ecc['corrected'] - base_ecc_corr})"
                    break
                if gsp.get("xids", 0) > base_xids:
                    abort_reason = f"xid_fault (xids={gsp['xids']} last={gsp.get('last_xid')})"
                    break
                if gsp.get("rpc_err", 0) > 0:
                    abort_reason = f"gsp_rpc_error (rpc_err={gsp['rpc_err']})"
                    break

        return {
            "ok": abort_reason is None,
            "abort_reason": abort_reason,
            "iterations": iters,
            "elapsed_s": round(time.monotonic() - t_start, 2),
            "avg_bw_gbs": round(sum(bw_samples) / len(bw_samples), 1) if bw_samples else 0.0,
            "peak_bw_gbs": round(max(bw_samples), 1) if bw_samples else 0.0,
            "peak_temp_c": round(peak_temp_c, 1),
            "peak_power_w": round(peak_power_w, 1),
            "peak_gpc_mhz": peak_gpc_mhz,
            "peak_mem_mhz": peak_mem_mhz,
            "moved_gb": round(total_copied_bytes / 1e9, 1),
        }
    finally:
        if db.value:
            lib.cuMemFree_v2(db.value)
        if da.value:
            lib.cuMemFree_v2(da.value)
        if ctx.value:
            lib.cuCtxDestroy_v2(ctx)


def validate_tune_bounds(
    gpc_off: int | None,
    mem_off: int | None,
    power_w: float | None,
    bounds: dict[str, int | None],
) -> list[str]:
    errs: list[str] = []
    if gpc_off is not None:
        lo = bounds.get("gpc_min") if bounds.get("gpc_min") is not None else -1000
        hi = bounds.get("gpc_max") if bounds.get("gpc_max") is not None else 1000
        if not (lo <= gpc_off <= hi):
            errs.append(f"gpc_offset={gpc_off} outside VBIOS [{lo}, {hi}] MHz")
    if mem_off is not None:
        lo = bounds.get("mem_min") if bounds.get("mem_min") is not None else -2000
        hi = bounds.get("mem_max") if bounds.get("mem_max") is not None else 6000
        if not (lo <= mem_off <= hi):
            errs.append(f"mem_offset={mem_off} outside VBIOS [{lo}, {hi}] MHz eff")
    if power_w is not None and not (100.0 <= power_w <= 600.0):
        errs.append(f"power_limit={power_w} W outside safety [100, 600] W")
    return errs


def apply_gpu_vals(hw: Path, gpc: int | None, mem: int | None, cap_uw: int | None) -> None:
    if cap_uw is not None:
        (hw / "power1_cap").write_text(f"{cap_uw}\n", encoding="utf-8")
    if gpc is not None:
        (NV_RS_PARAMS / "gpc_clk_offset_mhz").write_text(f"{gpc}\n", encoding="utf-8")
    if mem is not None:
        (NV_RS_PARAMS / "mem_clk_offset_mhz").write_text(f"{mem}\n", encoding="utf-8")


def cmd_tune(args: argparse.Namespace) -> int:
    if os.geteuid() != 0:
        print("ERROR: tune requires root", file=sys.stderr)
        return 1
    st0 = get_status(deep=False)
    if st0["driver"] != "nvidia_rs":
        print(f"ERROR: tune requires active nvidia_rs driver (found {st0['driver']})", file=sys.stderr)
        return 1
    hw = find_nvdriver_hwmon()
    if hw is None:
        print("ERROR: nvdriver hwmon node not found", file=sys.stderr)
        return 1

    gpc_target = 0 if args.reset else args.gpc_offset
    mem_target = 0 if args.reset else args.mem_offset
    pwr_target = 300.0 if args.reset else args.power_limit

    errs = validate_tune_bounds(gpc_target, mem_target, pwr_target, st0.get("llm_health", {}).get("clk_bounds_mhz", {}))
    if errs:
        out = {"ok": False, "reverted": False, "errors": errs}
        print(json.dumps(out, indent=2) if args.json else "ERROR: " + "; ".join(errs))
        return 1

    prev_gpc = read_int(NV_RS_PARAMS / "gpc_clk_offset_mhz") or 0
    prev_mem = read_int(NV_RS_PARAMS / "mem_clk_offset_mhz") or 0
    prev_cap_uw = read_int(hw / "power1_cap")
    base_ecc = st0.get("llm_health", {}).get("ecc", {})
    base_xids = st0.get("llm_health", {}).get("xids", 0)

    reverted = False
    verify_res: dict[str, Any] | None = None
    abort_reason: str | None = None
    try:
        apply_gpu_vals(hw, gpc_target, mem_target, int(round(pwr_target * 1e6)) if pwr_target is not None else None)
        if args.verify_secs > 0:
            verify_res = run_cuda_vram_stress(
                args.verify_secs, hw, args.max_temp_c,
                base_ecc.get("corrected", 0), base_ecc.get("uncorrected", 0), base_xids,
            )
            if not verify_res["ok"]:
                abort_reason = verify_res["abort_reason"]
    except Exception as exc:
        abort_reason = str(exc)

    if abort_reason is not None:
        try:
            apply_gpu_vals(hw, prev_gpc, prev_mem, prev_cap_uw)
            reverted = True
        except Exception as rev_exc:
            abort_reason = f"{abort_reason}; revert_failed={rev_exc}"

    st1 = get_status(deep=False)
    result = {
        "ok": abort_reason is None,
        "reverted": reverted,
        "abort_reason": abort_reason,
        "previous": {
            "gpc_offset_mhz": prev_gpc,
            "mem_offset_mhz": prev_mem,
            "power_cap_w": round(prev_cap_uw / 1e6, 2) if prev_cap_uw else None,
        },
        "active": {
            "gpc_offset_mhz": st1["params"].get("gpc_clk_offset_mhz"),
            "mem_offset_mhz": st1["params"].get("mem_clk_offset_mhz"),
            "power_cap_w": st1["sensors"].get("power_cap_w"),
        },
        "verify": verify_res,
    }
    if args.json:
        print(json.dumps(result, indent=2))
    else:
        tag = "OK" if result["ok"] else ("REVERTED" if reverted else "FAILED")
        print(
            f"[{tag}] gpc={result['active']['gpc_offset_mhz']} MHz "
            f"mem={result['active']['mem_offset_mhz']} MHz cap={result['active']['power_cap_w']} W"
        )
        if verify_res:
            print(
                f"  verify: {verify_res['elapsed_s']}s avg={verify_res['avg_bw_gbs']} GB/s "
                f"peak={verify_res['peak_bw_gbs']} GB/s temp={verify_res['peak_temp_c']}C "
                f"clk={verify_res['peak_gpc_mhz']}/{verify_res['peak_mem_mhz']} MHz"
            )
        if abort_reason:
            print(f"  reason: {abort_reason}")
    return 0 if result["ok"] else 2


def run_self_test() -> int:
    assert decode_bits(0x0, THROTTLE_BITS) == []
    assert decode_bits(0x5, THROTTLE_BITS) == ["gpu_idle", "sw_power_cap"]
    assert decode_bits(1 << 10, CPU_PERF_LIMIT_BITS) == ["PL1"]
    kv = parse_kv_line("running=1 gmc=1 rusd=1 xids=0 gpc_min_mhz=-1000 gpc_max_mhz=1000")
    assert kv["running"] == 1 and kv["gpc_min_mhz"] == -1000 and kv["gpc_max_mhz"] == 1000
    assert validate_tune_bounds(200, 2000, 300.0, {"gpc_min": -1000, "gpc_max": 1000, "mem_min": -2000, "mem_max": 6000}) == []
    assert len(validate_tune_bounds(1500, 0, 300.0, {"gpc_min": -1000, "gpc_max": 1000})) == 1

    snap_ok = {
        "gpu": {
            "sensors": {"temp_c": 63.0},
            "llm_health": {"xids": 0, "rpc_err": 0, "ecc": {"uncorrected": 0}, "pcie": {"fatal_errors": 0}},
            "deep": {
                "power_rails": {"connector_12v2x6": {"voltage_v": 11.74, "current_a": 19.4, "droop_vs_pcie_mv": 154.0, "eff_loop_mohm": 7.93}},
                "thermals": {"core_c": 63.0, "hotspot_c": 71.2, "hotspot_delta_c": 8.2, "gddr7_mem_c": 76.0},
            },
        },
        "cpu": {"pkg_temp_c": 72.0, "mmio_pl1_w": 200.0},
        "motherboard": {"rails_v": {"v12": 11.90}},
        "memory": {"dimm_temps": [{"slot": "5-0050", "temp_c": 48.0, "high_c": 55.0}]},
        "nvme": [{"dev": "nvme0n1", "model": "NVMe", "composite_c": 55.0, "sensor1_c": 60.0}],
    }
    assert evaluate_guard(snap_ok)["status"] == "OK"

    snap_melt = json.loads(json.dumps(snap_ok))
    snap_melt["gpu"]["deep"]["power_rails"]["connector_12v2x6"]["voltage_v"] = 11.25
    snap_melt["gpu"]["deep"]["power_rails"]["connector_12v2x6"]["droop_vs_pcie_mv"] = 420.0
    snap_melt["gpu"]["deep"]["power_rails"]["connector_12v2x6"]["eff_loop_mohm"] = 21.6
    g = evaluate_guard(snap_melt)
    assert g["status"] == "CRITICAL" and len(g["criticals"]) == 3
    print("SELF-TEST PASSED")
    return 0


def _print_gpu_human(st: dict[str, Any]) -> None:
    s = st["sensors"]
    h = st["llm_health"]
    d = st.get("deep", {})
    th = d.get("thermals", {})
    pr = d.get("power_rails", {})
    conn = pr.get("connector_12v2x6", {})
    die = d.get("die_info", {})
    print(
        f"GPU ({st['driver']} @ {st['pci_bdf']}): core={s.get('temp_c')}C "
        f"hotspot={th.get('hotspot_c')}C gddr7={th.get('gddr7_mem_c')}C | "
        f"pwr={s.get('power_w')}/{s.get('power_cap_w')}W clk={s.get('gpc_clock_mhz')}/{s.get('mem_clock_mhz')}MHz "
        f"vcore={s.get('core_volt_v')}V util={s.get('gpu_util_pct')}% {s.get('pstate')} "
        f"fan={s.get('fan_rpm')} rpm pwm={d.get('fan_pwm_pct')}%"
    )
    if conn:
        reff = f"{conn['eff_loop_mohm']}mOhm" if conn.get("eff_loop_mohm") is not None else "n/a(<2A)"
        print(
            f"  12V-2x6: {conn.get('voltage_v')}V @ {conn.get('current_a')}A ({conn.get('power_w')}W) "
            f"dV_vs_PCIe={conn.get('droop_vs_pcie_mv')}mV R_eff={reff} "
            f"pin_avg={conn.get('avg_a_per_pin')}A ({conn.get('pin_spec_pct')}% of 9.2A)"
        )
    if pr.get("nvvdd"):
        nv, ms = pr["nvvdd"], pr.get("msvdd", {})
        print(
            f"  rails:   NVVDD={nv.get('voltage_v')}V/{nv.get('current_a')}A/{nv.get('power_w')}W "
            f"MSVDD={ms.get('voltage_v')}V/{ms.get('current_a')}A/{ms.get('power_w')}W "
            f"PEX12V={pr.get('pex12v', {}).get('voltage_v')}V/{pr.get('pex12v', {}).get('power_w')}W"
        )
    if die:
        print(
            f"  die:     GPC={die.get('gpcs')} ({die.get('phys_gpc_mask')}) TPC={die.get('tpcs')} "
            f"SM={die.get('sms')} CUDA={die.get('cuda_cores')} ROP={die.get('rops')} "
            f"L2={die.get('l2_mib')}MiB {die.get('bus_bits')}b {die.get('ram_type')} ({die.get('ram_vendor')})"
        )
    if h:
        print(
            f"  health:  gsp={h.get('gsp_running')} rusd={h.get('rusd_linked')} init={h.get('gsp_init_ms')}ms "
            f"rpc={h.get('rpc_ok')}/{h.get('rpc_err')} xids={h.get('xids')} "
            f"vram={h.get('vram_used_mib')}/{h.get('vram_total_mib')}MiB pcie=Gen{h.get('pcie', {}).get('gen')}"
        )


def main() -> int:
    p = argparse.ArgumentParser(prog="nvdriver_ctl.py", description="Unified nvidia_rs GPU & System Telemetry / Safety Guard / Tuner")
    p.add_argument("--self-test", action="store_true", help="Run built-in unit checks")
    sub = p.add_subparsers(dest="cmd")

    p_st = sub.add_parser("status", help="Show live GPU telemetry, electrical rails, thermals & die info")
    p_st.add_argument("--json", action="store_true")
    p_st.add_argument("--fast", action="store_true", help="Skip deep RM electrical/thermal query")

    p_sys = sub.add_parser("system", help="Show full system telemetry (GPU + CPU + DDR5 + Mobo + NVMe)")
    p_sys.add_argument("--json", action="store_true")

    p_g = sub.add_parser("guard", help="Check 12V-2x6 connector-melt, thermal & fault safety tripwires")
    p_g.add_argument("--apply", action="store_true", help="Auto-clamp GPU to 250W & stock clocks on CRITICAL")
    p_g.add_argument("--json", action="store_true")

    p_h = sub.add_parser("health", help="Check GPU health (exit 0 healthy, 1 degraded)")
    p_h.add_argument("--json", action="store_true")
    p_h.add_argument("--cuda", action="store_true")
    p_h.add_argument("--max-temp-c", type=float, default=83.0)

    p_c = sub.add_parser("consumers", help="List processes holding GPU device nodes")
    p_c.add_argument("--json", action="store_true")

    p_t = sub.add_parser("tune", help="Apply VBIOS-clamped clocks/power with auto-reverting CUDA verifier")
    p_t.add_argument("--gpc-offset", type=int, default=None)
    p_t.add_argument("--mem-offset", type=int, default=None)
    p_t.add_argument("--power-limit", type=float, default=None)
    p_t.add_argument("--verify-secs", type=float, default=5.0)
    p_t.add_argument("--max-temp-c", type=float, default=83.0)
    p_t.add_argument("--reset", action="store_true")
    p_t.add_argument("--json", action="store_true")

    p_pl = sub.add_parser("cpu-pl1", help="Read or set Intel Raptor Lake MCHBAR MMIO PL1 limit (Watts)")
    p_pl.add_argument("watts", type=float, nargs="?", default=None, help="Target PL1 Watts [65..253] (omit to read)")
    p_pl.add_argument("--json", action="store_true")

    args = p.parse_args()
    if args.self_test:
        return run_self_test()

    if args.cmd == "status":
        st = get_status(deep=not args.fast)
        print(json.dumps(st, indent=2)) if args.json else _print_gpu_human(st)
        return 0

    if args.cmd == "system":
        snap = get_system_snapshot()
        if args.json:
            print(json.dumps(snap, indent=2))
        else:
            _print_gpu_human(snap["gpu"])
            c = snap["cpu"]
            print(
                f"CPU ({c.get('model')}): pkg={c.get('pkg_temp_c')}C pwr={c.get('pkg_power_w')}W "
                f"MSR_PL={c.get('msr_pl1_w')}/{c.get('msr_pl2_w')}W "
                f"MMIO_PL={c.get('mmio_pl1_w')}/{c.get('mmio_pl2_w')}W "
                f"ring={c.get('uncore_mhz')}MHz scx={c.get('scx_ops')} idle={c.get('cpuidle_governor')} "
                f"throttle={c.get('throttle_active')}"
            )
            m = snap["memory"]
            tm = m.get("timings", {})
            dimm_s = " ".join(f"{d['slot']}={d['temp_c']}C" for d in m.get("dimm_temps", []))
            print(
                f"DDR5: {m.get('speed_mts')} MT/s Gear {m.get('gear')} "
                f"CL{tm.get('tCL')}-{tm.get('tRCD')}-{tm.get('tRP')}-{tm.get('tRAS')} "
                f"tRC={tm.get('tRC')} tREFI={tm.get('tREFI_cycles')} | temps: {dimm_s}"
            )
            mb = snap["motherboard"]
            if mb.get("rails_v"):
                rv, fn, tp = mb.get("rails_v", {}), mb.get("fans_rpm", {}), mb.get("temps_c", {})
                print(
                    f"MOBO ({mb.get('board')}): +12V={rv.get('v12')}V +5V={rv.get('v5')}V +3.3V={rv.get('v3_3')}V "
                    f"Vcore={rv.get('vcore')}V VDD={rv.get('ddr5_vdd')}V | "
                    f"fans={fn} rpm | mobo={tp.get('motherboard_c')}C vrm={tp.get('vrm_aux_c')}C pch={tp.get('pch_c')}C"
                )
            for drv in snap["nvme"]:
                print(
                    f"NVMe {drv['dev']} ({drv['model']}): comp={drv['composite_c']}C "
                    f"s1={drv['sensor1_c']}C s2={drv['sensor2_c']}C sched={drv['scheduler']}"
                )
        return 0

    if args.cmd == "guard":
        snap = get_system_snapshot()
        g = evaluate_guard(snap)
        mitigated = False
        if not g["ok"] and args.apply and os.geteuid() == 0:
            hw = find_nvdriver_hwmon()
            if hw is not None and snap["gpu"]["driver"] == "nvidia_rs":
                try:
                    apply_gpu_vals(hw, 0, 0, 250_000_000)
                    mitigated = True
                except OSError as exc:
                    g["mitigation_error"] = str(exc)
        g["mitigated"] = mitigated
        if args.json:
            print(json.dumps(g, indent=2))
        else:
            print(f"[{g['status']}] mitigated={mitigated} crit={len(g['criticals'])} warn={len(g['warnings'])}")
            for msg in g["criticals"]:
                print(f"  CRIT: {msg}")
            for msg in g["warnings"]:
                print(f"  WARN: {msg}")
        return 0 if g["ok"] else 2

    if args.cmd == "health":
        st = get_status(deep=False)
        h = evaluate_health(st, max_temp_c=args.max_temp_c, check_cuda=args.cuda)
        if args.json:
            print(json.dumps(h, indent=2))
        else:
            print(
                f"{'HEALTHY' if h['ok'] else 'DEGRADED'} driver={h['driver']} temp={h['temp_c']}C "
                f"power={h['power_w']}/{h['power_cap_w']}W reasons={h['reasons']}"
            )
        return 0 if h["ok"] else 1

    if args.cmd == "consumers":
        c = list_consumers()
        if args.json:
            print(json.dumps(c, indent=2))
        else:
            for proc in c["processes"]:
                print(f"  pid={proc['pid']} {proc['comm']} devs={','.join(proc['devices'])}")
        return 0

    if args.cmd == "tune":
        return cmd_tune(args)

    if args.cmd == "cpu-pl1":
        if args.watts is None:
            c = get_cpu_telemetry()
            out = {
                "msr_pl1_w": c.get("msr_pl1_w"),
                "msr_pl2_w": c.get("msr_pl2_w"),
                "mmio_pl1_w": c.get("mmio_pl1_w"),
                "mmio_pl2_w": c.get("mmio_pl2_w"),
                "mmio_pl_locked": c.get("mmio_pl_locked"),
            }
            print(json.dumps(out, indent=2) if args.json else out)
            return 0
        if os.geteuid() != 0:
            print("ERROR: cpu-pl1 write requires root", file=sys.stderr)
            return 1
        res = set_cpu_mmio_pl1(args.watts)
        print(json.dumps(res, indent=2) if args.json else res)
        return 0

    p.print_help()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
