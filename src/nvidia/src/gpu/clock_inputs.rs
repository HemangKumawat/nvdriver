//! Direct020153 dependencies044886/020418/045098. These small bodies consume
//! actual owned FUSE/bus/table/memory state; they do not create a GPU owner
//! or supply a complete level factory. Missing services remain outer errors.
use super::{clock_cache, gv100::power::FusePolicy};
use core::num::{NonZeroU32, NonZeroU64};
use nv_rs_abi::NvStatus;

/// Retained object identity and GPU affinity. Identity is metadata, never a raw
/// pointer dereferenced by this module. Caller must retain the matching object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjectOwner {
    pub gpu: NonZeroU32,
    pub identity: NonZeroU64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartitionOwners {
    gpu: NonZeroU32,
    fuse: ObjectOwner,
    bus: ObjectOwner,
}
impl PartitionOwners {
    /// The actual GPU+1e78 and GPU+1f78 children, captured before query118.
    /// Never infer these children or their active HAL from a device ID.
    pub fn bind(gpu: NonZeroU32, fuse: ObjectOwner, bus: ObjectOwner) -> Result<Self, NvStatus> {
        if fuse.gpu != gpu || bus.gpu != gpu {
            return Err(NvStatus(0x40));
        }
        Ok(Self { gpu, fuse, bus })
    }
    /// Corroborate retained objects against a bounded original-layout snapshot.
    /// This never follows the original pointer values.
    pub fn decode_original_layout(
        gpu: NonZeroU32,
        bytes: &[u8],
        fuse: ObjectOwner,
        bus: ObjectOwner,
    ) -> Result<Self, NvStatus> {
        let result = Self::bind(gpu, fuse, bus)?;
        if read64(bytes, 0x1e78)? != fuse.identity.get()
            || read64(bytes, 0x1f78)? != bus.identity.get()
        {
            return Err(NvStatus(0x40));
        }
        Ok(result)
    }
}
/// All methods address the captured owner, including the post-diagnostic count
/// reread. Diagnostics may mutate the original bus object's live count.
pub trait PartitionIo {
    fn gpu_owner(&self) -> NonZeroU32;
    fn fuse_query_118(&mut self, fuse: ObjectOwner, key: u32) -> Result<FusePolicy, NvStatus>;
    fn bus_count_664(&mut self, bus: ObjectOwner) -> Result<u32, NvStatus>;
    /// Original047869(loge461ce3,3e1000,status),046747(status,3e).
    fn query_failure_diagnostic(&mut self, status: NvStatus) -> Result<(), NvStatus>;
    /// Original047869(loge461ce3,450000),046745(45). Mandatory, not a noop.
    fn zero_count_diagnostic(&mut self) -> Result<(), NvStatus>;
}
/// Exact044886. Executed FUSE failure is returned only AFTER its diagnostics;
/// unavailable diagnostics/query/count are outer Err and cannot be consumed as
/// an executed original status. Count shift is x86u32-masked even for32/64/etc.
pub fn partition_mask<B: PartitionIo>(
    owners: PartitionOwners,
    io: &mut B,
) -> Result<clock_cache::PartitionQuery, NvStatus> {
    if io.gpu_owner() != owners.gpu {
        return Err(NvStatus(0x40));
    }
    let disabled = match io.fuse_query_118(owners.fuse, 0xff000035)? {
        FusePolicy::Value(value) => value,
        FusePolicy::ProviderFailure(status) => {
            if status == NvStatus::OK {
                return Err(NvStatus(0x40));
            }
            io.query_failure_diagnostic(status)?;
            return Ok(clock_cache::PartitionQuery::ProviderFailure(status));
        }
    };
    let mut count = io.bus_count_664(owners.bus)?;
    if count == 0 {
        io.zero_count_diagnostic()?;
        count = io.bus_count_664(owners.bus)?;
    }
    Ok(clock_cache::PartitionQuery::Value(
        !disabled & (1_u32.wrapping_shl(count & 31).wrapping_sub(1)),
    ))
}
fn read64(bytes: &[u8], offset: usize) -> Result<u64, NvStatus> {
    crate::le::get::u64(bytes, offset).ok_or(NvStatus::INVALID_ARGUMENT)
}
fn read32(bytes: &[u8], offset: usize) -> Result<u32, NvStatus> {
    crate::le::get::u32(bytes, offset).ok_or(NvStatus::INVALID_ARGUMENT)
}
/// Real borrowed MemorySystem object; all untouched memory remains caller owned.
pub struct MemoryState<'a> {
    owner: ObjectOwner,
    bytes: &'a [u8],
}
impl<'a> MemoryState<'a> {
    pub fn bind(owner: ObjectOwner, bytes: &'a [u8]) -> Result<Self, NvStatus> {
        read32(bytes, 0x4384)?;
        Ok(Self { owner, bytes })
    }
    /// Exact045098, not an assumed flag/default when the object is unavailable.
    pub fn word_4384(&self, gpu: NonZeroU32) -> Result<u32, NvStatus> {
        if gpu != self.owner.gpu {
            return Err(NvStatus(0x40));
        }
        read32(self.bytes, 0x4384)
    }
}
/// Actual retained table referenced by ClockManager+810. No table fields are
/// synthesized; full020153 must decode the specific required layout separately.
pub struct Table<'a> {
    pub owner: ObjectOwner,
    pub bytes: &'a [u8],
}
pub trait TableIo {
    fn missing_table_diagnostic(&mut self, index: u32) -> Result<(), NvStatus>;
}
/// ClockManager snapshot and corresponding retained table objects. The object
/// collection is not a substitute for absent pointer slots or unknown bytes.
pub struct Tables<'a> {
    owner: ObjectOwner,
    clock: &'a [u8],
    tables: &'a [Table<'a>],
}
impl<'a> Tables<'a> {
    pub fn bind(
        owner: ObjectOwner,
        clock: &'a [u8],
        tables: &'a [Table<'a>],
    ) -> Result<Self, NvStatus> {
        read64(clock, 0x810)?;
        if tables.iter().any(|t| t.owner.gpu != owner.gpu) {
            return Err(NvStatus(0x40));
        }
        // Ambiguous duplicate identities cannot select an arbitrary payload.
        for (i, table) in tables.iter().enumerate() {
            if tables[..i]
                .iter()
                .any(|t| t.owner.identity == table.owner.identity)
            {
                return Err(NvStatus::INVALID_ARGUMENT);
            }
        }
        Ok(Self {
            owner,
            clock,
            tables,
        })
    }
    /// Exact020418: selected null falls back to slot0; both observed null calls
    /// original diagnostic then returns None. Unknown pointer is an outer error,
    /// never interpreted as null. Out-of-bounds indices are rejected safely.
    pub fn lookup<B: TableIo>(
        &self,
        gpu: NonZeroU32,
        index: u32,
        io: &mut B,
    ) -> Result<Option<&Table<'a>>, NvStatus> {
        if gpu != self.owner.gpu {
            return Err(NvStatus(0x40));
        }
        let offset = usize::try_from(index)
            .ok()
            .and_then(|i| i.checked_mul(8))
            .and_then(|i| i.checked_add(0x810))
            .ok_or(NvStatus::INVALID_ARGUMENT)?;
        let mut identity = read64(self.clock, offset)?;
        if identity == 0 {
            identity = read64(self.clock, 0x810)?;
        }
        if identity == 0 {
            io.missing_table_diagnostic(index)?;
            return Ok(None);
        }
        self.tables
            .iter()
            .find(|t| t.owner.identity.get() == identity)
            .map(Some)
            .ok_or(NvStatus::NOT_SUPPORTED)
    }
}

/// Real factory services used by the concrete cache adapter. Captures are live
/// at the044886 entry, after engine query, not cached during unrelated setup.
pub trait CacheServices: PartitionIo {
    fn capture_partition_owners(&mut self) -> Result<PartitionOwners, NvStatus>;
    fn memory_engine_mask_8c0(&mut self) -> Result<u64, NvStatus>;
    fn cache_query_failure_diagnostic(&mut self, status: NvStatus) -> Result<(), NvStatus>;
}
pub struct CacheAdapter<'a, B: CacheServices> {
    services: &'a mut B,
}
impl<'a, B: CacheServices> CacheAdapter<'a, B> {
    pub fn new(services: &'a mut B) -> Self {
        Self { services }
    }
}
impl<B: CacheServices> clock_cache::Io for CacheAdapter<'_, B> {
    fn engine_mask_8c0(&mut self) -> Result<u64, NvStatus> {
        self.services.memory_engine_mask_8c0()
    }
    fn partition_query_044886(&mut self) -> Result<clock_cache::PartitionQuery, NvStatus> {
        let owners = self.services.capture_partition_owners()?;
        partition_mask(owners, self.services)
    }
    fn partition_query_failure_diagnostic(&mut self, status: NvStatus) -> Result<(), NvStatus> {
        self.services.cache_query_failure_diagnostic(status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    include!("clock_inputs_oracle.rs");
    fn nz(x: u32) -> NonZeroU32 {
        NonZeroU32::new(x).unwrap()
    }
    fn owner(x: u64) -> ObjectOwner {
        ObjectOwner {
            gpu: nz(1),
            identity: NonZeroU64::new(x).unwrap(),
        }
    }
    fn bindings() -> PartitionOwners {
        PartitionOwners::bind(nz(1), owner(10), owner(20)).unwrap()
    }
    struct Io {
        count: u32,
        disabled: u32,
        mode: u32,
        status: u32,
        diagnostics: u32,
        query_diagnostics: u32,
        calls: u32,
        unavailable: bool,
        diagnostic_unavailable: bool,
        table_diagnostics: u32,
    }
    fn io() -> Io {
        Io {
            count: 0,
            disabled: 0,
            mode: 0,
            status: 0,
            diagnostics: 0,
            query_diagnostics: 0,
            calls: 0,
            unavailable: false,
            diagnostic_unavailable: false,
            table_diagnostics: 0,
        }
    }
    impl PartitionIo for Io {
        fn gpu_owner(&self) -> NonZeroU32 {
            nz(1)
        }
        fn fuse_query_118(&mut self, fuse: ObjectOwner, key: u32) -> Result<FusePolicy, NvStatus> {
            assert_eq!(fuse, owner(10));
            assert_eq!(key, 0xff000035);
            self.calls += 1;
            if self.unavailable {
                return Err(NvStatus::NOT_SUPPORTED);
            }
            Ok(if self.status == 0 {
                FusePolicy::Value(self.disabled)
            } else {
                FusePolicy::ProviderFailure(NvStatus(self.status))
            })
        }
        fn bus_count_664(&mut self, bus: ObjectOwner) -> Result<u32, NvStatus> {
            assert_eq!(bus, owner(20));
            Ok(self.count)
        }
        fn query_failure_diagnostic(&mut self, status: NvStatus) -> Result<(), NvStatus> {
            assert_eq!(status, NvStatus(self.status));
            self.query_diagnostics += 1;
            if self.diagnostic_unavailable {
                Err(NvStatus::NOT_SUPPORTED)
            } else {
                Ok(())
            }
        }
        fn zero_count_diagnostic(&mut self) -> Result<(), NvStatus> {
            self.diagnostics += 1;
            if self.diagnostic_unavailable {
                return Err(NvStatus::NOT_SUPPORTED);
            }
            match self.mode {
                1 => self.count = 1,
                2 => self.count = 32,
                _ => (),
            };
            Ok(())
        }
    }
    impl TableIo for Io {
        fn missing_table_diagnostic(&mut self, _index: u32) -> Result<(), NvStatus> {
            self.table_diagnostics += 1;
            if self.diagnostic_unavailable {
                Err(NvStatus::NOT_SUPPORTED)
            } else {
                Ok(())
            }
        }
    }
    fn mix(hash: &mut u64, value: u32) {
        for b in value.to_le_bytes() {
            *hash = (*hash ^ u64::from(b)).wrapping_mul(1099511628211);
        }
    }
    #[test]
    fn original_c_53616_query_table_and_memory_cases() {
        let mut hash = 14695981039346656037_u64;
        let mut cases = 0;
        for c in 0..260 {
            for mask in 0..34 {
                for mode in 0..3 {
                    for failure in 0..2 {
                        let mut io = io();
                        io.count = match c {
                            256 => 256,
                            257 => 512,
                            258 => u32::MAX,
                            259 => 0x80000000,
                            _ => c,
                        };
                        io.disabled = match mask {
                            0 => 0,
                            33 => u32::MAX,
                            _ => 1 << (mask - 1),
                        };
                        io.mode = mode;
                        io.status = if failure == 0 { 0 } else { 0x51 };
                        let (status, out) = match partition_mask(bindings(), &mut io).unwrap() {
                            clock_cache::PartitionQuery::Value(x) => (0, x),
                            clock_cache::PartitionQuery::ProviderFailure(status) => {
                                (status.0, 0x12345678)
                            }
                        };
                        for x in [
                            status,
                            out,
                            io.count,
                            io.diagnostics,
                            io.query_diagnostics,
                            io.calls,
                        ] {
                            mix(&mut hash, x);
                        }
                        cases += 1;
                    }
                }
            }
        }
        for layout in 0..16 {
            for index in 0..4 {
                let mut bytes = [0_u8; 0x830];
                for i in 0..4 {
                    let value: u64 = if layout & (1 << i) != 0 {
                        0x100 + i as u64
                    } else {
                        0
                    };
                    bytes[0x810 + i * 8..0x818 + i * 8].copy_from_slice(&value.to_le_bytes());
                }
                let tables = core::array::from_fn::<_, 4, _>(|i| Table {
                    owner: owner(0x100 + i as u64),
                    bytes: &[],
                });
                let store = Tables::bind(owner(30), &bytes, &tables).unwrap();
                let mut io = io();
                let table = store.lookup(nz(1), index, &mut io).unwrap();
                mix(
                    &mut hash,
                    table.map_or(0, |t| t.owner.identity.get() as u32),
                );
                mix(&mut hash, io.table_diagnostics);
                cases += 1;
            }
        }
        for i in 0..512 {
            let mut bytes = [0_u8; 0x4388];
            bytes[0x4384..].copy_from_slice(&(0xabc00000_u32 ^ (i * 0x117)).to_le_bytes());
            mix(
                &mut hash,
                MemoryState::bind(owner(40), &bytes)
                    .unwrap()
                    .word_4384(nz(1))
                    .unwrap(),
            );
            cases += 1;
        }
        assert_eq!(cases, ORIGINAL_CASES);
        assert_eq!(hash, ORIGINAL_HASH);
    }
    #[test]
    fn unavailable_services_and_unknown_owners_are_not_executed_failures_or_null() {
        let mut io = io();
        io.unavailable = true;
        assert_eq!(
            partition_mask(bindings(), &mut io),
            Err(NvStatus::NOT_SUPPORTED)
        );
        assert_eq!(io.query_diagnostics, 0);
        io.unavailable = false;
        io.status = 0x51;
        io.diagnostic_unavailable = true;
        assert_eq!(
            partition_mask(bindings(), &mut io),
            Err(NvStatus::NOT_SUPPORTED)
        );
        io.status = 0;
        assert_eq!(
            partition_mask(bindings(), &mut io),
            Err(NvStatus::NOT_SUPPORTED)
        );
        assert_eq!(
            PartitionOwners::bind(nz(2), owner(10), owner(20)),
            Err(NvStatus(0x40))
        );
        let mut bytes = [0_u8; 0x830];
        bytes[0x818..0x820].copy_from_slice(&0x100_u64.to_le_bytes());
        let store = Tables::bind(owner(30), &bytes, &[]).unwrap();
        io.diagnostic_unavailable = false;
        assert!(matches!(
            store.lookup(nz(1), 1, &mut io),
            Err(NvStatus::NOT_SUPPORTED)
        ));
        assert_eq!(io.table_diagnostics, 0);
        assert!(matches!(
            store.lookup(nz(2), 0, &mut io),
            Err(NvStatus(0x40))
        ));
        assert!(matches!(
            store.lookup(nz(1), u32::MAX, &mut io),
            Err(NvStatus::INVALID_ARGUMENT)
        ));
        io.diagnostic_unavailable = true;
        assert!(matches!(
            store.lookup(nz(1), 0, &mut io),
            Err(NvStatus::NOT_SUPPORTED)
        ));
        assert!(matches!(
            MemoryState::bind(owner(40), &[0; 4]),
            Err(NvStatus::INVALID_ARGUMENT)
        ));
    }
    #[test]
    fn original_layout_binding_rejects_wrong_or_short_snapshot() {
        let mut bytes = [0_u8; 0x1f80];
        bytes[0x1e78..0x1e80].copy_from_slice(&10_u64.to_le_bytes());
        bytes[0x1f78..].copy_from_slice(&20_u64.to_le_bytes());
        assert_eq!(
            PartitionOwners::decode_original_layout(nz(1), &bytes, owner(10), owner(20)),
            Ok(bindings())
        );
        assert_eq!(
            PartitionOwners::decode_original_layout(nz(1), &bytes, owner(11), owner(20)),
            Err(NvStatus(0x40))
        );
        assert_eq!(
            PartitionOwners::decode_original_layout(nz(1), &bytes[..0x1f78], owner(10), owner(20)),
            Err(NvStatus::INVALID_ARGUMENT)
        );
    }
    impl CacheServices for Io {
        fn capture_partition_owners(&mut self) -> Result<PartitionOwners, NvStatus> {
            Ok(bindings())
        }
        fn memory_engine_mask_8c0(&mut self) -> Result<u64, NvStatus> {
            Ok(4)
        }
        fn cache_query_failure_diagnostic(&mut self, status: NvStatus) -> Result<(), NvStatus> {
            assert_eq!(status, NvStatus(0x51));
            self.table_diagnostics += 1;
            Ok(())
        }
    }
    #[test]
    fn concrete_cache_adapter_executes_nested_query_and_failure_diagnostics() {
        let mut records = [super::super::clock_pool::Record {
            valid: 7,
            word_4: 8,
            word_8: 9,
            flags_c: 0xffffffff,
        }; 130];
        let mut io = io();
        io.count = 4;
        io.disabled = 1;
        clock_cache::initialize_base(&mut records, &mut CacheAdapter::new(&mut io)).unwrap();
        assert_eq!(records[0].valid, 0x90bc90);
        assert_eq!(records[2].valid, 0x130180);
        assert_eq!(io.calls, 1);
        assert_eq!(io.query_diagnostics, 0);
        io.status = 0x51;
        clock_cache::initialize_base(&mut records, &mut CacheAdapter::new(&mut io)).unwrap();
        assert_eq!(records[0].valid, 0x9a3c90);
        assert_eq!(records[2].valid, 0x132180);
        assert_eq!(io.calls, 2);
        assert_eq!(io.query_diagnostics, 1);
        assert_eq!(io.table_diagnostics, 1);
        io.diagnostic_unavailable = true;
        assert_eq!(
            clock_cache::initialize_base(&mut records, &mut CacheAdapter::new(&mut io)),
            Err(NvStatus::NOT_SUPPORTED)
        );
        assert_eq!(io.table_diagnostics, 1); // Outer failure never becomes second original diagnostic.
    }
}
