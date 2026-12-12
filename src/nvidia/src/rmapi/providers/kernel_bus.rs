//! Host capabilities of a GPU's bus object: `kbusGetDeviceCaps` `_nv039407rm`, reached from
//! 0x801402 through `_nv022229rm` -> `_nv013913rm` (the per-GPU loop of a device; this
//! driver builds one-GPU devices only).
//!
//! The three-byte table starts cleared. Byte 2 bit 6 (`EXPLICIT_CACHE_FLUSH_REQD`) is set
//! when the chipset object (system+0x208) does not carry the I/O-coherent property (+0x6a,
//! set by its constructor, cleared by the chipset set-up of some ARM host bridges). Byte 2
//! bit 5 (`CPU_WRITE_WAR_BUG_420495`) is set when the first host bridge is an NVIDIA one
//! (vendor +0xaa) and either the GPU byte +0x93f is set or the bridge device id (+0xa8) is
//! in 0x800..=0x807. Executed with every input varied (`gpu-slice3b`).

pub const HOST_CAPS_BYTES: usize = 3;
const CAP_EXPLICIT_CACHE_FLUSH: u8 = 0x40;
const CAP_CPU_WRITE_WAR: u8 = 0x20;
const VENDOR_NVIDIA: u16 = 0x10de;

/// The chipset inputs: the first host bridge of the machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chipset {
    /// Chipset object +0x6a.
    pub io_coherent: bool,
    /// Chipset object +0xaa and +0xa8: PCI vendor and device id of the first host bridge.
    pub bridge_vendor: u16,
    pub bridge_device: u16,
    /// Collected once by the shared read-only PCI collector, before profile selection.
    pub platform: Option<crate::gpu::chipset::PciFacts>,
}

impl Chipset {
    /// What the chipset constructor leaves before any host bridge is identified.
    pub const fn new() -> Self {
        Self {
            io_coherent: true,
            bridge_vendor: 0,
            bridge_device: 0,
            platform: None,
        }
    }
}

impl Default for Chipset {
    fn default() -> Self {
        Self::new()
    }
}

// Published R620 nvcst.h vendorName table; independent of chipset setup.
fn chipset_vendor_name(vendor: u16) -> &'static [u8] {
    match vendor {
        0x10de => b"NVIDIA",
        0x8086 => b"Intel",
        0x1106 => b"VIA",
        0x1166 => b"ServerWorks",
        0x1042 => b"Micron",
        0x1344 => b"Micron",
        0x106b => b"Apple",
        0x1039 => b"SiS",
        0x1002 => b"ATI",
        0x1279 => b"Transmeta",
        0x103c => b"HP",
        0x1022 => b"AMD",
        0x10b9 => b"ALi",
        0x10e8 => b"AppliedMicro",
        0x1014 => b"IBM",
        0x177d => b"MarvellThunderX2",
        0x1b36 => b"QemuRedhat",
        0x1def => b"AmpereComputing",
        0x19e5 => b"Huawei",
        0x15b3 => b"Mellanox",
        0x1d0f => b"Amazon",
        0x10cf => b"Fujitsu",
        0x17cd => b"Cadence",
        0x13b5 => b"ARM",
        0x1ded => b"Alibaba",
        0x17cb => b"Qualcomm",
        0xf15e => b"SiFive",
        0x1556 => b"PLDA",
        0x1db7 => b"Phytium",
        _ => b"Unknown",
    }
}

/// Exact R620 156-byte CPU-owned query. Other releases are not converted here.
pub fn r620_chipset_info(
    info: Option<&crate::gpu::gsp_gmc::CoreLogic>,
    params: &mut [u8],
) -> nv_rs_abi::NvStatus {
    use crate::{le::idx, rmapi::status};
    if params.len() != 156 {
        return status::INVALID_PARAM_STRUCT;
    }
    for off in [0, 4, 8, 12] {
        idx::put_u32_opaque(params, off, u32::MAX);
    }
    idx::put_u32(params, 16, 0); // No SLI bond has been discovered by this adapter.
    let mut vendor = 0xffff;
    let mut subvendor = 0xffff;
    let mut name: &[u8] = b"Unknown";
    let mut flags = u32::from(cfg!(target_arch = "x86_64")) << 1;
    let mut chipset_id = 0x1000;
    if let Some(info) = info {
        for (base, bus) in [(0, &info.chipset), (8, &info.fhb)] {
            idx::put_u16(params, base, bus.vendor_id);
            idx::put_u16(params, base + 2, bus.device_id);
            idx::put_u16(params, base + 4, bus.subvendor_id);
            idx::put_u16(params, base + 6, bus.subdevice_id);
        }
        vendor = info.chipset.vendor_id;
        subvendor = info.chipset.subvendor_id;
        if info.chipset_id == 0x1043 {
            name = b"X370/X399/X470/ TRX40/X570/WRX80";
        }
        flags |= ((info.flags >> 34) & 1) as u32;
        chipset_id = info.chipset_id;
    }
    for (base, text) in [
        (20, chipset_vendor_name(vendor)),
        (52, chipset_vendor_name(subvendor)),
        (84, name),
        (116, b"Unknown".as_slice()),
    ] {
        // Published portStringCopy writes a terminator and leaves the tail alone.
        let len = text.len().min(31);
        idx::copy(&mut params[base..base + len], &text[..len]);
        params[base + len] = 0;
    }
    idx::put_u32(params, 148, flags);
    idx::put_u32(params, 152, chipset_id);
    status::OK
}

/// `_nv039407rm` with no earlier table to reconcile. `gpu_93f` is the GPU byte +0x93f.
pub fn host_caps(chipset: &Chipset, gpu_93f: bool) -> [u8; HOST_CAPS_BYTES] {
    let mut caps = [0u8; HOST_CAPS_BYTES];
    if !chipset.io_coherent {
        caps[2] |= CAP_EXPLICIT_CACHE_FLUSH;
    }
    if chipset.bridge_vendor == VENDOR_NVIDIA
        && (gpu_93f || chipset.bridge_device.wrapping_sub(0x800) < 8)
    {
        caps[2] |= CAP_CPU_WRITE_WAR;
    }
    caps
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_intel_host_bridge_sets_nothing() {
        let chipset = Chipset {
            io_coherent: true,
            bridge_vendor: 0x8086,
            bridge_device: 0x800,
            platform: None,
        };
        assert_eq!(host_caps(&chipset, true), [0, 0, 0]);
        assert_eq!(host_caps(&Chipset::new(), false), [0, 0, 0]);
    }
}
