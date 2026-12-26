//! Recovered selected-candidate tail of `_nv059933rm` (063cd770 onward).
//! Source priority is a prerequisite, not supplied by this constructor tail.
use super::{
    rom_bit, rom_cache,
    rom_dcb_factory::Gv100PfFactory,
    rom_descriptors,
    rom_fw::{self, Backend, CopyOwner},
    rom_patch, rom_transform,
    rom_validate::SafetyError,
};
use nv_rs_abi::NvStatus;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State<const N: usize> {
    /// Reused exactly as original060125 when a list already exists.
    pub descriptors: Option<rom_descriptors::Descriptors<N>>,
    pub patch: rom_patch::State,
    pub fd8: u32,
    pub descriptor_diagnostic_1248: u8,
    pub checksum_2f4: u32,
    pub size_124c: u32,
    pub primary_1250: u32,
    pub field_1254: u32,
    pub field_1258: u64,
    pub field_1260: u8,
    pub bytes_12a0: [u8; 47],
}
impl<const N: usize> Default for State<N> {
    fn default() -> Self {
        Self {
            descriptors: None,
            patch: rom_patch::State {
                bit_offset_2f8: 0,
                primary_510: 0,
                dcb_17c: 0,
            },
            fd8: 0,
            descriptor_diagnostic_1248: 0x34,
            checksum_2f4: 0,
            size_124c: 0,
            primary_1250: 0,
            field_1254: 0,
            field_1258: 0,
            field_1260: 0,
            bytes_12a0: [0; 47],
        }
    }
}
/// Optional diagnostic observation, not a registry storage provider. The real
/// shipped Linux leaf executes first and never writes a registry database.
pub trait RegistryObserver {
    fn called(&mut self, name: &'static [u8], bytes: &[u8], status: NvStatus);
}
pub enum Registry<'a> {
    /// Actual GPU+994 platform-managed mode skips both registry calls.
    PlatformManaged,
    ShippedLinux {
        source: u8,
        observer: Option<&'a mut dyn RegistryObserver>,
    },
}
/// Actual selected Linux049860 body: unconditionalNV56, no argument reads or
/// storage writes. Original caller ignores both results.
pub const fn linux_registry_store() -> NvStatus {
    NvStatus::NOT_SUPPORTED
}
/// Actual selected Linux049791/049790 bodies used after cache-source lookup.
pub const fn linux_registry_query() -> NvStatus {
    NvStatus::NOT_SUPPORTED
}
pub const fn linux_registry_load() -> NvStatus {
    NvStatus::NOT_SUPPORTED
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub status: NvStatus,
    pub parse_status: NvStatus,
    pub parse_diagnostic: Option<u8>,
    pub normalize_status: NvStatus,
    pub registry_status: Option<[NvStatus; 2]>,
    pub transform_status: Option<NvStatus>,
    /// Original executes this call only after successful transform, ignores
    /// its returned NVstatus, but retains the actual metadata mutations.
    pub ignored_dcb_status: Option<NvStatus>,
    pub published: Option<rom_cache::Handle>,
    pub fw: Option<rom_fw::Outcome>,
    pub image_cleared: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Safety(SafetyError),
    DescriptorCapacity,
    Transform(rom_transform::Error),
    Cache(NvStatus),
}
/// Original059989: retain the most recent matching descriptor until both types
/// have been seen, then immediately return the wrapping difference.
pub fn security_size(entries: &[rom_descriptors::Descriptor]) -> u32 {
    let (mut primary, mut extension) = (None, None);
    for entry in entries {
        match entry.code_type {
            0 => primary = Some(entry.bytes),
            0xe0 => extension = Some(entry.relative_offset),
            _ => {}
        }
        if let (Some(bytes), Some(offset)) = (primary, extension) {
            return offset.wrapping_sub(bytes);
        }
    }
    0
}
/// The owning factory must establish CPU descriptor policy (GPU921=false and
/// selected168=false), actual winning source, metadata and register route.
/// Caller releases its temporary candidate on every returned Outcome, including
/// failure, while retaining cache publication and FW cleanup ownership. Errors
/// are explicit safety bounds rather than invented original status codes.
#[allow(clippy::too_many_arguments)]
pub fn finish_selected<
    const N: usize,
    S: rom_cache::Storage,
    F: Backend,
    R: rom_transform::Registers,
>(
    backing: &mut [u8],
    declared: &mut usize,
    state: &mut State<N>,
    factory: Gv100PfFactory,
    packed_pci: u32,
    platform_92b: bool,
    register_routes: &mut R,
    registry: Registry<'_>,
    cache: &mut rom_cache::Cache<S>,
    owner_key: u64,
    fw: &mut CopyOwner<F>,
    gpu_530c: u32,
) -> Result<Outcome, Error> {
    if *declared > backing.len() {
        return Err(Error::Safety(SafetyError::Bounds));
    }
    let mut parse_diagnostic = None;
    let parse_status = if state.descriptors.is_some() {
        NvStatus::OK
    } else {
        match rom_descriptors::parse_owned_gv100(&backing[..*declared]) {
            Ok(list) => {
                state.descriptors = Some(list);
                NvStatus::OK
            }
            Err(rom_descriptors::Error::InvalidData(value)) => {
                parse_diagnostic = Some(value);
                state.descriptor_diagnostic_1248 = value;
                NvStatus(0x25)
            }
            Err(rom_descriptors::Error::Safety(e)) => return Err(Error::Safety(e)),
            Err(rom_descriptors::Error::Capacity) => return Err(Error::DescriptorCapacity),
        }
    };
    let normalized =
        rom_descriptors::normalize_prefix(&mut backing[..*declared]).map_err(Error::Safety)?;
    *declared = normalized.bytes;
    state.field_1260 = 0;
    state.fd8 = 0;
    state.field_1254 = 1;
    state.field_1258 = 0;
    crate::le::idx::zero(&mut state.bytes_12a0);
    let mut result = Outcome {
        status: NvStatus::OK,
        parse_status,
        parse_diagnostic,
        normalize_status: normalized.status,
        registry_status: None,
        transform_status: None,
        ignored_dcb_status: None,
        published: None,
        fw: None,
        image_cleared: false,
    };
    if state.patch.bit_offset_2f8 == 0 {
        let location = rom_bit::locate(&backing[..*declared], 0).map_err(Error::Safety)?;
        state.patch.bit_offset_2f8 = location.offset;
        if location.status != NvStatus::OK {
            state.fd8 = 0x1f;
            *declared = 0;
            result.status = location.status;
            result.image_cleared = true;
            return Ok(result);
        }
    }
    if let Registry::ShippedLinux {
        source,
        mut observer,
    } = registry
    {
        let image_status = linux_registry_store();
        if let Some(o) = observer.as_mut() {
            o.called(b"vbios", &backing[..*declared], image_status);
        }
        let source_status = linux_registry_store();
        if let Some(o) = observer.as_mut() {
            o.called(b"vbiosSource", &[source], source_status);
        }
        result.registry_status = Some([image_status, source_status]);
    }
    let transformed = rom_transform::transform(
        backing,
        declared,
        state.patch.bit_offset_2f8,
        register_routes,
    )
    .map_err(Error::Transform)?;
    result.transform_status = Some(transformed);
    if transformed == NvStatus::OK {
        result.ignored_dcb_status = Some(
            factory
                .verify_replacement(
                    &backing[..*declared],
                    packed_pci,
                    platform_92b,
                    &mut state.patch,
                )
                .map_err(Error::Safety)?,
        );
    }
    let image = &backing[..*declared];
    if image.len() < 4 {
        return Err(Error::Safety(SafetyError::Bounds));
    }
    state.checksum_2f4 = image
        .as_chunks::<4>()
        .0
        .iter()
        .fold(0u32, |sum, b| sum.wrapping_add(crate::le::idx::u32(b, 0)));
    let entries = state
        .descriptors
        .as_ref()
        .map(|d| d.entries())
        .unwrap_or(&[]);
    state.size_124c = security_size(entries);
    state.primary_1250 = entries
        .iter()
        .find(|e| e.code_type == 0)
        .map_or(0, |e| e.bytes);
    let handoff = cache.handoff(image, state.checksum_2f4, owner_key);
    result.status = handoff.status;
    result.published = handoff.published;
    if handoff.status == NvStatus::OK {
        let handle = handoff.published.ok_or(Error::Cache(NvStatus(0x40)))?;
        let firmware = fw.run(Some(cache.bytes(handle).map_err(Error::Cache)?), gpu_530c);
        result.status = firmware.status;
        result.fw = Some(firmware);
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    extern crate std;
    use self::std::{cell::Cell, rc::Rc, vec, vec::Vec};
    use super::*;
    struct Case {
        spec: [u32; 13],
        status: u32,
        declared: usize,
        bit: u32,
        primary: u32,
        dcb: u32,
        fd8: u32,
        diagnostic: u8,
        checksum: u32,
        size: u32,
        primary_size: u32,
        digest: u64,
        published: bool,
        cache_count: usize,
        cache_owners: usize,
        fw: bool,
        fw_digest: u64,
        parse: u32,
        normalized: u32,
        transform: u32,
        dcb_status: u32,
        registry_count: usize,
        registry_digest: u64,
    }
    include!("rom_tail_vectors.rs");
    struct SizeCase {
        entries: [[u32; 3]; 3],
        count: usize,
        result: u32,
    }
    include!("rom_security_size_vectors.rs");
    fn digest(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf29ce484222325u64, |s, b| {
            (s ^ u64::from(*b)).wrapping_mul(0x100000001b3)
        })
    }
    fn w16(data: &mut [u8], o: usize, v: u16) {
        data[o..o + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn w32(data: &mut [u8], o: usize, v: u32) {
        data[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn image(spec: [u32; 13]) -> Vec<u8> {
        let mut b = vec![0; 4096];
        w16(&mut b, 0, 0xaa55);
        b[2] = 2;
        w16(&mut b, 0x18, 0x40);
        w32(&mut b, 0x40, 0x52494350);
        w32(&mut b, 0x44, 0x1db510de);
        b[0x4f] = 3;
        w16(&mut b, 0x50, 4);
        b[0x55] = 0x80;
        if spec[0] != 0 {
            b[128..140].copy_from_slice(&[0xff, 0xb8, 0x42, 0x49, 0x54, 0, 0, 0, 12, 8, 2, 0]);
            b[139] = 0u8.wrapping_sub(b[128..139].iter().fold(0u8, |s, v| s.wrapping_add(*v)));
            b[140..144].copy_from_slice(&[b'B', if spec[2] != 0 { 2 } else { 1 }, 28, 0]);
            w32(&mut b, 144, 256);
            b[148..152].copy_from_slice(&[b'i', 1, 11, 0]);
            w32(&mut b, 152, 384);
            w32(&mut b, 256, 0x12340001);
            w32(&mut b, 384, 0x12340002);
        }
        w16(&mut b, 0x36, 0x1a0);
        b[0x1a0..0x1a4].copy_from_slice(&[0x40, 23, 5, 8]);
        w32(&mut b, 0x1a6, 0x4edcbdcb);
        if spec[2] != 0 {
            w16(&mut b, 282, 1024);
            b[1024..1032].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
            w32(&mut b, 1032, 0xaabbccdd);
            w32(&mut b, 1036, 0x12345678);
            b[1040..1046].copy_from_slice(&[1, 13, 0, 1, 3, 0]);
            w32(&mut b, 1046, 0);
            w32(&mut b, 1050, 5);
            b[1054] = 2;
            b[1060..1065].copy_from_slice(&[32, 3, 0xde, 0xad, 0xbe]);
        }
        if spec[2] == 2 {
            w32(&mut b, 0x1a6, 0x12345678);
        }
        if spec[2] == 3 {
            w32(&mut b, 384, 0x99990002);
        }
        if spec[0] == 2 {
            w16(&mut b, 0, 0x1234);
        }
        b[2048..2052].copy_from_slice(&[0xab, 0xcd, 0xef, 0x12]);
        b[2047] = 0u8
            .wrapping_sub(b[..2047].iter().fold(0u8, |s, v| s.wrapping_add(*v)))
            .wrapping_add(u8::from(spec[3] == 0));
        b
    }
    struct Storage {
        fail: Rc<Cell<bool>>,
    }
    impl rom_cache::Storage for Storage {
        type Buffer = Vec<u8>;
        fn allocate(&mut self, bytes: usize) -> Result<Vec<u8>, NvStatus> {
            if self.fail.replace(false) {
                Err(NvStatus(0x51))
            } else {
                Ok(vec![0; bytes])
            }
        }
        fn free(&mut self, _: Vec<u8>) {}
    }
    struct Firmware {
        failure: u32,
        bytes: Vec<u8>,
        present: bool,
    }
    impl Backend for Firmware {
        type Descriptor = u32;
        type Mapping = u32;
        fn create(&mut self, spec: rom_fw::Create) -> Result<u32, NvStatus> {
            if self.failure == 1 {
                return Err(NvStatus(0x51));
            }
            self.present = true;
            self.bytes = vec![0; spec.bytes as usize];
            Ok(1)
        }
        fn set_tag(&mut self, _: u32, tag: u32) -> Result<(), NvStatus> {
            assert_eq!(tag, 61);
            Ok(())
        }
        fn allocate(&mut self, _: u32) -> Result<(), NvStatus> {
            if self.failure == 2 {
                Err(NvStatus(0x51))
            } else {
                Ok(())
            }
        }
        fn map_cpu(&mut self, _: u32, _: rom_fw::Map) -> Result<u32, NvStatus> {
            if self.failure == 3 {
                Err(NvStatus(0x1f))
            } else {
                Ok(2)
            }
        }
        fn copy(&mut self, _: u32, _: u32, image: &[u8]) -> Result<(), NvStatus> {
            self.bytes.copy_from_slice(image);
            Ok(())
        }
        fn unmap_cpu(&mut self, _: u32, _: u32) -> Result<(), NvStatus> {
            Ok(())
        }
        fn free(&mut self, _: u32) -> Result<(), NvStatus> {
            self.bytes.clear();
            Ok(())
        }
        fn destroy(&mut self, _: u32) -> Result<(), NvStatus> {
            self.present = false;
            Ok(())
        }
    }
    struct Registers;
    impl rom_transform::Registers for Registers {
        fn read_selected(&mut self, _: u32) -> Result<u32, NvStatus> {
            panic!("no register predicates in these original cases")
        }
    }
    struct CallObserver {
        records: Vec<Vec<u8>>,
    }
    impl RegistryObserver for CallObserver {
        fn called(&mut self, name: &'static [u8], bytes: &[u8], status: NvStatus) {
            assert_eq!(status, NvStatus::NOT_SUPPORTED);
            assert_eq!(
                name,
                if self.records.is_empty() {
                    &b"vbios"[..]
                } else {
                    &b"vbiosSource"[..]
                }
            );
            self.records.push(bytes.to_vec());
        }
    }
    #[test]
    fn complete_original_tail_statuses_bytes_metadata_cache_and_firmware_match() {
        for (index, c) in TAIL_CASES.iter().enumerate() {
            let mut bytes = image(c.spec);
            let mut declared = c.spec[12] as usize;
            let mut state = State::<8>::default();
            state.patch.bit_offset_2f8 = c.spec[1];
            state.patch.primary_510 = 0xaabbccdd;
            state.patch.dcb_17c = 0x11223344;
            if c.spec[11] != 0 {
                let mut previous = image(c.spec);
                w16(&mut previous, 0x50, 1);
                previous[511] = 0;
                previous[511] =
                    0u8.wrapping_sub(previous[..512].iter().fold(0u8, |s, v| s.wrapping_add(*v)));
                state.descriptors =
                    Some(rom_descriptors::parse_owned_gv100(&previous[..512]).unwrap());
            }
            let failure = Rc::new(Cell::new(false));
            let mut cache = rom_cache::Cache::new(Storage {
                fail: failure.clone(),
            });
            for owner in 1..=c.spec[9] {
                assert_eq!(
                    cache.handoff(&[0; 8], 0, u64::from(owner)).status,
                    NvStatus::OK
                );
            }
            failure.set(c.spec[7] != 0);
            let mut fw = CopyOwner::new(Firmware {
                failure: c.spec[8],
                bytes: Vec::new(),
                present: false,
            });
            let mut observer = CallObserver {
                records: Vec::new(),
            };
            let registry = if c.spec[5] != 0 {
                Registry::PlatformManaged
            } else {
                Registry::ShippedLinux {
                    source: c.spec[6] as u8,
                    observer: Some(&mut observer),
                }
            };
            let got = finish_selected(
                &mut bytes,
                &mut declared,
                &mut state,
                Gv100PfFactory::select(0x14, 0, super::super::RuntimeVariant::PfMonolithic)
                    .unwrap(),
                0x1db510de,
                c.spec[4] != 0,
                &mut Registers,
                registry,
                &mut cache,
                999,
                &mut fw,
                c.spec[10],
            )
            .unwrap();
            assert_eq!(
                (
                    got.status.0,
                    declared,
                    state.patch.bit_offset_2f8,
                    state.patch.primary_510,
                    state.patch.dcb_17c
                ),
                (c.status, c.declared, c.bit, c.primary, c.dcb),
                "case {index}"
            );
            assert_eq!(
                (
                    state.fd8,
                    state.checksum_2f4,
                    state.size_124c,
                    state.primary_1250
                ),
                (c.fd8, c.checksum, c.size, c.primary_size),
                "case {index}"
            );
            assert_eq!(
                state.descriptor_diagnostic_1248, c.diagnostic,
                "case {index} descriptor diagnostic"
            );
            assert_eq!(digest(&bytes), c.digest, "case {index} bytes");
            assert_eq!(
                (
                    got.published.is_some(),
                    cache.count(),
                    cache.owner_count(),
                    fw.backend().present
                ),
                (c.published, c.cache_count, c.cache_owners, c.fw),
                "case {index} cache/FW"
            );
            if c.fw {
                assert_eq!(
                    digest(&fw.backend().bytes),
                    c.fw_digest,
                    "case {index} firmware bytes"
                );
            }
            assert_eq!(
                (
                    got.parse_status.0,
                    got.normalize_status.0,
                    got.transform_status.map_or(u32::MAX, |s| s.0),
                    got.ignored_dcb_status.map_or(u32::MAX, |s| s.0)
                ),
                (c.parse, c.normalized, c.transform, c.dcb_status),
                "case {index} stage statuses"
            );
            assert_eq!(
                got.registry_status,
                if c.registry_count == 0 {
                    None
                } else {
                    Some([NvStatus::NOT_SUPPORTED; 2])
                }
            );
            assert_eq!(
                observer.records.len(),
                c.registry_count,
                "case {index} registry"
            );
            if !observer.records.is_empty() {
                assert_eq!(digest(&observer.records[0]), c.registry_digest);
                assert_eq!(observer.records[1], [c.spec[6] as u8]);
            }
            assert_eq!(
                (
                    state.field_1254,
                    state.field_1258,
                    state.field_1260,
                    state.bytes_12a0
                ),
                (1, 0, 0, [0; 47])
            );
            fw.cleanup().unwrap();
        }
    }
    #[test]
    fn descriptor_order_size_and_safety_failure_preserve_staging() {
        use rom_descriptors::Descriptor;
        for c in SIZE_CASES {
            let entries = c.entries.map(|e| Descriptor {
                relative_offset: e[0],
                bytes: e[1],
                code_type: e[2] as u8,
                extension_offset: 0,
            });
            assert_eq!(security_size(&entries[..c.count]), c.result);
        }
        let d = |relative_offset, bytes, code_type| Descriptor {
            relative_offset,
            bytes,
            code_type,
            extension_offset: 0,
        };
        assert_eq!(
            security_size(&[d(100, 8, 0), d(500, 16, 0), d(4096, 64, 0xe0)]),
            4080
        );
        assert_eq!(
            security_size(&[d(10, 4, 0xe0), d(20, 4, 0xe0), d(0, 32, 0)]),
            20u32.wrapping_sub(32)
        );
        assert_eq!(
            security_size(&[d(0, 8, 0), d(100, 4, 0xe0), d(200, 4, 0xe0)]),
            92
        );
        assert_eq!(security_size(&[d(0, 8, 0)]), 0);
        let mut data = [0; 2];
        let mut declared = 3;
        let mut state = State::<1>::default();
        let mut cache = rom_cache::Cache::new(Storage {
            fail: Rc::new(Cell::new(false)),
        });
        let mut fw = CopyOwner::new(Firmware {
            failure: 0,
            bytes: Vec::new(),
            present: false,
        });
        assert_eq!(
            finish_selected(
                &mut data,
                &mut declared,
                &mut state,
                Gv100PfFactory::select(0x14, 0, super::super::RuntimeVariant::PfMonolithic)
                    .unwrap(),
                0,
                false,
                &mut Registers,
                Registry::PlatformManaged,
                &mut cache,
                0,
                &mut fw,
                0
            ),
            Err(Error::Safety(SafetyError::Bounds))
        );
        assert_eq!(declared, 3);
        assert_eq!(cache.count(), 0);
        assert!(fw.is_empty());
    }
}
