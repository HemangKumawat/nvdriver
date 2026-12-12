//! Read-only host PCI identity and the reviewed R620 OBJCL translation.
//!
//! Raw revisions remain facts. Published `clFindFHBAndGetChipsetInfoIndex`
//! copies only four chipset IDs into a zero-initialized OBJCL, so its firmware
//! chipset revision is zero while the first host bridge revision is copied.

use super::gsp_gmc::{BusInfo, CoreLogic};

/// Shared C/Rust collector ABI (`kernel-open/nvidia/chipset_info.h`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PciFacts {
    /// device | vendor << 16 | subdevice << 32 | subvendor << 48.
    pub host: u64,
    pub chipset: u64,
    pub host_revision: u32,
    pub chipset_revision: u32,
}

impl Default for PciFacts {
    fn default() -> Self {
        Self {
            host: u64::MAX,
            chipset: u64::MAX,
            host_revision: 0,
            chipset_revision: 0,
        }
    }
}

/// This port is tied to the reviewed release, not to a presumed stable class ID
/// or query layout across all GMC releases (R580's AMD class differs too).
pub fn supports(profile: &crate::profile::DriverProfile) -> bool {
    cfg!(target_arch = "x86_64") && core::ptr::eq(profile, &crate::profile::v620_85_02::PROFILE)
}

fn bus(ids: u64, revision: u8) -> BusInfo {
    BusInfo {
        device_id: ids as u16,
        vendor_id: (ids >> 16) as u16,
        subdevice_id: (ids >> 32) as u16,
        subvendor_id: (ids >> 48) as u16,
        revision_id: revision,
    }
}

/// Exact reviewed AMD X370/X399 setup. Unknown IDs stay unknown; this does not
/// implement other vendors' platform-specific workarounds or ARM coherence.
pub fn r620_core_logic(facts: &PciFacts, config_accessible: bool) -> CoreLogic {
    let amd = facts.chipset as u32 == 0x1022_790e;
    CoreLogic {
        flags: u64::from(config_accessible)
            | (1 << 32)
            | if amd { (1 << 7) | (1 << 37) } else { 0 },
        chipset_id: if amd { 0x1043 } else { 0x1000 },
        fhb: bus(facts.host, facts.host_revision as u8),
        chipset: bus(facts.chipset, 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_revision_and_release_boundaries() {
        let facts = PciFacts {
            host: 0x1043_8761_1022_1450,
            chipset: 0x1043_8761_1022_790e,
            host_revision: 2,
            chipset_revision: 0x51,
        };
        let info = r620_core_logic(&facts, true);
        assert_eq!(info.flags, 1 | (1 << 7) | (1 << 32) | (1 << 37));
        assert_eq!(
            (
                info.chipset_id,
                info.fhb.revision_id,
                info.chipset.revision_id
            ),
            (0x1043, 2, 0)
        );
        assert_eq!(facts.chipset_revision, 0x51);
        for id in [u64::MAX, 0x8086_790e, 0x1022_1450] {
            let unknown = r620_core_logic(
                &PciFacts {
                    chipset: id,
                    ..facts
                },
                false,
            );
            assert_eq!((unknown.chipset_id, unknown.flags), (0x1000, 1 << 32));
        }
        for p in crate::profile::PROFILES {
            assert_eq!(
                supports(p),
                cfg!(target_arch = "x86_64") && p.version == "620.85.02"
            );
        }
    }
}
