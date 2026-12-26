//! Real coherent SYS-only seven-buffer VM for the first selected GV100 program.
//! Preparation/freeze never installs a channel or claims GPU execution.
use crate::{dma::LinuxDma, gpu::GpuLease, instance::LinuxInstance, page_tables::UnpublishedRoot};
use core::{
    ffi::c_void,
    mem::{self, ManuallyDrop},
    ptr::{self, NonNull},
};
use nv_rs_abi::NvStatus;
use nv_rs_core::{
    dma::{self, Constraints, Handle, Manager, Pin, PinKind},
    gpu::pf_construct::{PciSelection, Profile},
    mmu::{
        self,
        instance::InstancePin,
        ramin::Word,
        table_store::{self, TablePins},
        Aperture, Architecture, Protection, Pte,
    },
};
const PAGE: u64 = 4096;
const ROLES: usize = 7;
const TABLES: usize = 5;
unsafe extern "C" {
    fn nv_rs_clock_store_alloc(bytes: usize) -> *mut c_void;
    fn nv_rs_clock_store_free(pointer: *mut c_void) -> i32;
    fn nv_rs_clock_store_process_context() -> bool;
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Role {
    Code = 0,
    Constants = 1,
    Output = 2,
    Qmd = 3,
    Completion = 4,
    Pushbuffer = 5,
    Gpfifo = 6,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Building,
    Writable,
    Frozen,
    Failed,
    Closing,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    State,
    Layout,
    Input,
    Gpu(i32),
    Profile(NvStatus),
    Dma(dma::Error),
    Backend(dma::BackendError),
    Tables(table_store::Error),
    Instance(mmu::instance::Error),
}
#[derive(Clone, Copy)]
pub struct Layout {
    base: u64,
    limit: u64,
}
impl Layout {
    /// Independent per-instance VA namespace, with seven adjacent 4K mappings in
    /// one 2MiB range. Completion VA satisfies QMD2.2's 40-bit release field.
    pub fn from_base(base: u64) -> Result<Self, Error> {
        let end = base.checked_add(PAGE * ROLES as u64).ok_or(Error::Layout)?;
        let limit = (base | ((1u64 << 21) - 1))
            .checked_add(1)
            .ok_or(Error::Layout)?;
        if base == 0
            || base & (PAGE - 1) != 0
            || end > limit
            || limit > 1u64 << 49
            || base + PAGE * 4 >= 1u64 << 40
        {
            return Err(Error::Layout);
        }
        Ok(Self { base, limit })
    }
    pub fn address(self, role: Role) -> u64 {
        self.base + role as u64 * PAGE
    }
    pub fn limit(self) -> u64 {
        self.limit
    }
}
pub struct Program<'a> {
    pub code: &'a [u8],
    pub constants: &'a [u8],
    pub output_initial: &'a [u8],
    pub qmd: &'a [u8],
}
struct Workspace {
    gpu: Option<ManuallyDrop<GpuLease>>,
    layout: Layout,
    phase: Phase,
    buffers: Option<Manager<LinuxDma, ROLES>>,
    handles: [Option<Handle>; ROLES],
    pins: [Option<Pin>; ROLES],
    root: Option<UnpublishedRoot<TABLES>>,
    root_pins: Option<TablePins<TABLES>>,
    instance: Option<LinuxInstance>,
    instance_pin: Option<InstancePin>,
    pending: Option<LinuxDma>,
    completion_observed: Option<u32>,
}
pub struct SmallVm {
    pointer: Option<NonNull<Workspace>>,
}
pub struct PrepareFailure {
    pub error: Error,
    pub owner: Option<SmallVm>,
    pub gpu: Option<GpuLease>,
}
fn constraints() -> Constraints {
    Constraints {
        dma_bits: 32,
        max_segment_bytes: u64::MAX,
        segment_boundary_mask: u64::MAX,
    }
}
impl SmallVm {
    /// # Safety
    /// pci is the same actual driver-owned PCI lease as gpu. Caller owns module
    /// execution context and serializes probe/removal, and calls from sleepable
    /// process context without holding any spinlock, RCU read-side lock, or the
    /// GPU operation mutex (required by `GpuLease::lock_register_io`). No
    /// original-owned GPU is admitted. This creates unpublished coherent memory
    /// only; actual engine, root/TLB/IRQ/channel initialization remains a
    /// separate required owner.
    pub unsafe fn prepare(
        gpu: GpuLease,
        pci: *mut c_void,
        layout: Layout,
        program: Program<'_>,
    ) -> Result<Self, PrepareFailure> {
        // SAFETY: Process context is checked before allocating `Workspace` via
        // `nv_rs_clock_store_alloc`; every field of `Workspace` is initialized via raw field
        // pointers before forming any reference; and `build` inherits `prepare`'s `# Safety`
        // contract for `pci` and `GpuLease::lock_register_io`.
        unsafe {
            if !nv_rs_clock_store_process_context() {
                return Err(PrepareFailure {
                    error: Error::Gpu(-11),
                    owner: None,
                    gpu: Some(gpu),
                });
            }
            let Some(pointer) = NonNull::new(
                nv_rs_clock_store_alloc(mem::size_of::<Workspace>()).cast::<Workspace>(),
            ) else {
                return Err(PrepareFailure {
                    error: Error::Gpu(-12),
                    owner: None,
                    gpu: Some(gpu),
                });
            };
            let raw = pointer.as_ptr();
            // Construct into actual allocated storage: no large temporary owner on
            // the kernel stack, and every initialized child stays reachable on error.
            ptr::addr_of_mut!((*raw).gpu).write(Some(ManuallyDrop::new(gpu)));
            ptr::addr_of_mut!((*raw).layout).write(layout);
            ptr::addr_of_mut!((*raw).phase).write(Phase::Building);
            ptr::addr_of_mut!((*raw).buffers).write(None);
            ptr::addr_of_mut!((*raw).handles).write([None; ROLES]);
            for index in 0..ROLES {
                ptr::addr_of_mut!((*raw).pins)
                    .cast::<Option<Pin>>()
                    .add(index)
                    .write(core::hint::black_box(None));
            }
            ptr::addr_of_mut!((*raw).root).write(None);
            ptr::addr_of_mut!((*raw).root_pins).write(None);
            ptr::addr_of_mut!((*raw).instance).write(None);
            ptr::addr_of_mut!((*raw).instance_pin).write(None);
            ptr::addr_of_mut!((*raw).pending).write(None);
            ptr::addr_of_mut!((*raw).completion_observed).write(None);
            let mut owner = Self {
                pointer: Some(pointer),
            };
            match owner.build(pci, program) {
                Ok(()) => Ok(owner),
                Err(error) => {
                    owner.work_mut().unwrap().phase = Phase::Failed;
                    Err(PrepareFailure {
                        error,
                        owner: Some(owner),
                        gpu: None,
                    })
                }
            }
        }
    }
    fn work(&self) -> Result<&Workspace, Error> {
        // SAFETY: While `self.pointer` is `Some`, it points to the fully initialized `Workspace`
        // allocation exclusively owned by `self`.
        Ok(unsafe { self.pointer.ok_or(Error::State)?.as_ref() })
    }
    fn work_mut(&mut self) -> Result<&mut Workspace, Error> {
        // SAFETY: While `self.pointer` is `Some`, `&mut self` grants exclusive access to the
        // fully initialized `Workspace` allocation.
        Ok(unsafe { self.pointer.as_mut().ok_or(Error::State)?.as_mut() })
    }
    #[inline(never)]
    unsafe fn build(&mut self, pci: *mut c_void, program: Program<'_>) -> Result<(), Error> {
        // SAFETY: Called only from `prepare`, whose `# Safety` contract guarantees `pci` is the
        // live driver-owned PCI handle matching `gpu` and that the caller is in sleepable process
        // context without holding any spinlock, RCU read lock, or the GPU operation mutex
        // (satisfying `lock_register_io` and `LinuxDma::from_owned_pci`).
        unsafe {
            if program.code.is_empty()
                || [
                    program.code,
                    program.constants,
                    program.output_initial,
                    program.qmd,
                ]
                .iter()
                .any(|b| b.len() > PAGE as usize)
            {
                return Err(Error::Input);
            }
            let work = self.work_mut()?;
            let gpu = work.gpu.as_ref().ok_or(Error::State)?;
            if !gpu.matches_pci(pci) {
                return Err(Error::Gpu(-22));
            }
            let boot = gpu.boot().map_err(Error::Gpu)?;
            let pci_info = gpu.pci_identity().map_err(Error::Gpu)?;
            let virtualization = if (boot.boot1 >> 16) & 3 == 1 {
                Some(
                    gpu.lock_register_io()
                        .map_err(Error::Gpu)?
                        .read(0x8f020)
                        .map_err(Error::Gpu)?,
                )
            } else {
                None
            };
            Profile::from_normal_pci(&PciSelection {
                boot42: boot.boot42,
                boot4: boot.boot1,
                virtualization_8f020: virtualization,
                linux_is_virtfn: pci_info.is_virtfn,
            })
            .map_err(Error::Profile)?;
            Self::create_buffers(work, pci)?;
            let buffers = work.buffers.as_mut().ok_or(Error::State)?;
            Self::initialize_buffers(buffers, &mut work.handles, program)?;
            Self::create_root(work, pci)?;
            Self::map_buffers(work)?;
            Self::create_instance(work, pci)?;
            work.phase = Phase::Writable;
            Ok(())
        }
    }
    #[inline(never)]
    unsafe fn create_buffers(work: &mut Workspace, pci: *mut c_void) -> Result<(), Error> {
        // SAFETY: Called from `build` after verifying `gpu.matches_pci(pci)` under `prepare`'s
        // `# Safety` contract, so `pci` is a live driver-owned PCI device for `from_owned_pci`.
        unsafe {
            let backend = LinuxDma::from_owned_pci(pci, 32).map_err(Error::Backend)?;
            work.buffers = Some(match Manager::new_retaining(backend, constraints()) {
                Ok(m) => m,
                Err((e, b)) => {
                    work.pending = Some(b);
                    return Err(Error::Dma(e));
                }
            });
            Ok(())
        }
    }
    #[inline(never)]
    fn initialize_buffers(
        buffers: &mut Manager<LinuxDma, ROLES>,
        handles: &mut [Option<Handle>; ROLES],
        program: Program<'_>,
    ) -> Result<(), Error> {
        for slot in handles.iter_mut() {
            let handle = match buffers.allocate(PAGE, PAGE) {
                Ok(h) => h,
                Err(e) => {
                    *slot = e.retained;
                    return Err(Error::Dma(e.error));
                }
            };
            *slot = Some(handle);
            for offset in (0..PAGE).step_by(64) {
                buffers
                    .write_cpu(handle, offset, &[0; 64])
                    .map_err(Error::Dma)?;
            }
        }
        for (role, data) in [
            (Role::Code, program.code),
            (Role::Constants, program.constants),
            (Role::Output, program.output_initial),
            (Role::Qmd, program.qmd),
        ] {
            buffers
                .write_cpu(handles[role as usize].ok_or(Error::State)?, 0, data)
                .map_err(Error::Dma)?;
        }
        for handle in handles.iter().flatten() {
            buffers
                .sync_for_device(*handle, 0, PAGE)
                .map_err(Error::Dma)?;
        }
        Ok(())
    }
    #[inline(never)]
    unsafe fn create_root(work: &mut Workspace, pci: *mut c_void) -> Result<(), Error> {
        // SAFETY: Called from `build` after verifying `gpu.matches_pci(pci)` under `prepare`'s
        // `# Safety` contract, so `pci` is a live driver-owned PCI device for `from_owned_pci`.
        unsafe {
            let backend = LinuxDma::from_owned_pci(pci, 32).map_err(Error::Backend)?;
            let manager = match Manager::new_retaining(backend, constraints()) {
                Ok(m) => m,
                Err((e, b)) => {
                    work.pending = Some(b);
                    return Err(Error::Dma(e));
                }
            };
            work.root = Some(UnpublishedRoot::uninitialized(
                manager,
                Architecture::Volta,
                false,
            ));
            work.root
                .as_mut()
                .ok_or(Error::State)?
                .initialize()
                .map_err(Error::Tables)
        }
    }
    #[inline(never)]
    fn map_buffers(work: &mut Workspace) -> Result<(), Error> {
        let root = work.root.as_mut().ok_or(Error::State)?;
        let buffers = work.buffers.as_ref().ok_or(Error::State)?;
        for (index, role) in [
            Role::Code,
            Role::Constants,
            Role::Output,
            Role::Qmd,
            Role::Completion,
            Role::Pushbuffer,
            Role::Gpfifo,
        ]
        .into_iter()
        .enumerate()
        {
            let info = buffers
                .info(work.handles[index].ok_or(Error::State)?)
                .map_err(Error::Dma)?;
            let address = info
                .mapping
                .ok_or(Error::Dma(dma::Error::NotMapped))?
                .address;
            root.map_4k(
                work.layout.address(role),
                Pte {
                    address,
                    aperture: Aperture::SystemCoherent,
                    protection: if !(2..5).contains(&index) {
                        Protection::ReadOnly
                    } else {
                        Protection::ReadWrite
                    },
                    cached: true,
                    access_counters_disabled: false,
                },
            )
            .map_err(Error::Tables)?;
        }
        Ok(())
    }
    #[inline(never)]
    unsafe fn create_instance(work: &mut Workspace, pci: *mut c_void) -> Result<(), Error> {
        // SAFETY: Called from `build` after verifying `gpu.matches_pci(pci)` under `prepare`'s
        // `# Safety` contract, so `pci` is a live driver-owned PCI device for `from_owned_pci`.
        unsafe {
            let root_address = work
                .root
                .as_ref()
                .ok_or(Error::State)?
                .dma_address()
                .map_err(Error::Tables)?;
            let backend = LinuxDma::from_owned_pci(pci, 32).map_err(Error::Backend)?;
            let manager = match Manager::new_retaining(backend, constraints()) {
                Ok(m) => m,
                Err((e, b)) => {
                    work.pending = Some(b);
                    return Err(Error::Dma(e));
                }
            };
            work.instance = Some(LinuxInstance::new(manager));
            let instance = work.instance.as_mut().ok_or(Error::State)?;
            instance.initialize().map_err(Error::Instance)?;
            instance
                .initialize_gv100_small_vm(root_address, work.layout.limit())
                .map_err(Error::Instance)?;
            instance.flush_system_memory().map_err(Error::Instance)?;
            Ok(())
        }
    }
    pub fn matches_gpu(&self, gpu: &GpuLease) -> bool {
        self.work()
            .ok()
            .and_then(|w| w.gpu.as_ref())
            .is_some_and(|owner| owner.same_owner(gpu))
    }
    pub fn gpu_reference(&self) -> Result<GpuLease, Error> {
        self.work()?
            .gpu
            .as_ref()
            .ok_or(Error::State)?
            .try_clone()
            .map_err(Error::Gpu)
    }
    /// Device-visible DMA identity for diagnostics/physical fields only. It is
    /// neither the per-instance GPU VA nor a BAR2 virtual address.
    pub fn buffer_dma_address(&self, role: Role) -> Result<u64, Error> {
        let w = self.work()?;
        w.buffers
            .as_ref()
            .ok_or(Error::State)?
            .info(w.handles[role as usize].ok_or(Error::State)?)
            .map_err(Error::Dma)?
            .mapping
            .map(|m| m.address)
            .ok_or(Error::Dma(dma::Error::NotMapped))
    }
    pub fn phase(&self) -> Result<Phase, Error> {
        Ok(self.work()?.phase)
    }
    pub fn gpu_va(&self, role: Role) -> Result<u64, Error> {
        Ok(self.work()?.layout.address(role))
    }
    pub fn root_address(&self) -> Result<u64, Error> {
        self.work()?
            .root
            .as_ref()
            .ok_or(Error::State)?
            .dma_address()
            .map_err(Error::Tables)
    }
    pub fn instance_address(&self) -> Result<u64, Error> {
        self.work()?
            .instance
            .as_ref()
            .ok_or(Error::State)?
            .dma_address()
            .map_err(Error::Instance)
    }
    pub fn inspect_mapping(&mut self, role: Role) -> Result<[u64; 5], Error> {
        let w = self.work_mut()?;
        if w.phase != Phase::Writable {
            return Err(Error::State);
        }
        w.root
            .as_mut()
            .ok_or(Error::State)?
            .inspect_4k(w.layout.address(role))
            .map_err(Error::Tables)
    }
    pub fn read_instance(&mut self, offset: u64, bytes: &mut [u8]) -> Result<(), Error> {
        let w = self.work_mut()?;
        if w.phase != Phase::Writable {
            return Err(Error::State);
        }
        w.instance
            .as_mut()
            .ok_or(Error::State)?
            .read_unpublished(offset, bytes)
            .map_err(Error::Instance)
    }
    /// Only exact FIFO/RAMFC-owned words; VM PDB/limit/ATS/masks/subcontexts
    /// cannot be overwritten by the channel builder. Commit at most five words.
    pub fn commit_ramfc(&mut self, words: &[Word]) -> Result<(), Error> {
        if words.iter().any(|w| {
            w.offset & 3 != 0
                || !(w.offset < 0x200 || matches!(w.offset, 0x210 | 0x214 | 0x218 | 0x220 | 0x224))
        }) {
            return Err(Error::Input);
        }
        let w = self.work_mut()?;
        if w.phase != Phase::Writable {
            return Err(Error::State);
        }
        let instance = w.instance.as_mut().ok_or(Error::State)?;
        let result = instance
            .commit_words(words)
            .and_then(|()| instance.flush_system_memory())
            .map_err(Error::Instance);
        if result.is_err() {
            w.phase = Phase::Failed;
        }
        result
    }
    pub fn write_buffer(&mut self, role: Role, offset: u64, bytes: &[u8]) -> Result<(), Error> {
        let w = self.work_mut()?;
        if w.phase != Phase::Writable || role == Role::Completion {
            return Err(Error::State);
        }
        let manager = w.buffers.as_mut().ok_or(Error::State)?;
        let h = w.handles[role as usize].ok_or(Error::State)?;
        manager.write_cpu(h, offset, bytes).map_err(Error::Dma)?;
        manager
            .sync_for_device(h, offset, bytes.len() as u64)
            .map_err(Error::Dma)
    }
    pub fn read_buffer(&mut self, role: Role, offset: u64, bytes: &mut [u8]) -> Result<(), Error> {
        let w = self.work_mut()?;
        if w.phase != Phase::Writable {
            return Err(Error::State);
        }
        let manager = w.buffers.as_mut().ok_or(Error::State)?;
        let h = w.handles[role as usize].ok_or(Error::State)?;
        manager
            .sync_for_cpu(h, offset, bytes.len() as u64)
            .map_err(Error::Dma)?;
        manager.read_cpu(h, offset, bytes).map_err(Error::Dma)
    }
    pub fn freeze(&mut self) -> Result<(), Error> {
        let w = self.work_mut()?;
        if w.phase != Phase::Writable {
            return Err(Error::State);
        }
        let manager = w.buffers.as_mut().ok_or(Error::State)?;
        let completion = w.handles[Role::Completion as usize].ok_or(Error::State)?;
        manager
            .write_cpu(completion, 0, &[0u8; 4])
            .map_err(Error::Dma)?;
        manager
            .sync_for_device(completion, 0, 4)
            .map_err(Error::Dma)?;
        w.completion_observed = None;
        w.phase = Phase::Failed;
        let root = w.root.as_mut().ok_or(Error::State)?;
        root.freeze_retaining(&mut w.root_pins)
            .map_err(Error::Tables)?;
        w.instance_pin = Some(
            w.instance
                .as_mut()
                .ok_or(Error::State)?
                .freeze()
                .map_err(Error::Instance)?,
        );
        let manager = w.buffers.as_mut().ok_or(Error::State)?;
        for i in 0..ROLES {
            w.pins[i] = Some(
                manager
                    .pin(w.handles[i].ok_or(Error::State)?, PinKind::GpuMapping)
                    .map_err(Error::Dma)?,
            );
        }
        w.phase = Phase::Frozen;
        Ok(())
    }
    /// # Safety
    /// An actual submitted QMD must release this coherent word after its writes
    /// using the verified GPU system-memory release protocol. Nonzero expected
    /// value avoids interpreting the initialized0 as completion. A match alone
    /// does not quiesce the channel, instance, TLB or any other resource.
    pub unsafe fn completion_word(&mut self, expected: u32) -> Result<u32, Error> {
        // SAFETY: `Phase::Frozen` verifies the completion buffer is mapped and pinned, offset 0
        // is 4-byte aligned within the 4 KiB page, and caller's `# Safety` contract guarantees
        // the GPU release protocol for `read_shared_word`.
        unsafe {
            let w = self.work_mut()?;
            if w.phase != Phase::Frozen || expected == 0 {
                return Err(Error::State);
            }
            w.gpu
                .as_ref()
                .ok_or(Error::State)?
                .identity()
                .map_err(Error::Gpu)?;
            let manager = w.buffers.as_mut().ok_or(Error::State)?;
            let h = w.handles[Role::Completion as usize].ok_or(Error::State)?;
            let info = manager.info(h).map_err(Error::Dma)?;
            let value = manager
                .backend()
                .read_shared_word(
                    &info.backing,
                    &info.mapping.ok_or(Error::Dma(dma::Error::NotMapped))?,
                    0,
                )
                .map_err(Error::Backend)?;
            w.completion_observed = None;
            if value == expected {
                manager.sync_for_cpu(h, 0, PAGE).map_err(Error::Dma)?;
                w.completion_observed = Some(expected);
            }
            Ok(value)
        }
    }
    /// # Safety
    /// The verified QMD release is the last writer to this output range; no
    /// later GPU job/device producer races these reads. All VM pins stay held.
    pub unsafe fn output_word_after_release(
        &mut self,
        expected: u32,
        index: u32,
    ) -> Result<u32, Error> {
        // SAFETY: `Phase::Frozen` and `completion_observed == Some(expected)` confirm the output
        // page is mapped and pinned and the QMD release was observed; `index < 1024` keeps
        // `index * 4` 4-byte aligned within the 4 KiB output page; caller guarantees no racing GPU
        // writer.
        unsafe {
            let w = self.work_mut()?;
            if w.phase != Phase::Frozen
                || w.completion_observed != Some(expected)
                || expected == 0
                || index >= 1024
            {
                return Err(Error::State);
            }
            w.gpu
                .as_ref()
                .ok_or(Error::State)?
                .identity()
                .map_err(Error::Gpu)?;
            let manager = w.buffers.as_ref().ok_or(Error::State)?;
            let info = manager
                .info(w.handles[Role::Output as usize].ok_or(Error::State)?)
                .map_err(Error::Dma)?;
            manager
                .backend()
                .read_shared_word(
                    &info.backing,
                    &info.mapping.ok_or(Error::Dma(dma::Error::NotMapped))?,
                    u64::from(index) * 4,
                )
                .map_err(Error::Backend)
        }
    }
    /// # Safety
    /// Actual channel/runlist/instance/translation/IRQ/deferred references and
    /// in-flight work are removed and completed. Bind or semaphore status alone
    /// is insufficient. The owner stays on its GPU operation/cleanup path.
    pub unsafe fn thaw_after_gpu_quiescence(&mut self) -> Result<(), Error> {
        // SAFETY: Caller's `# Safety` contract guarantees full GPU quiescence across channel,
        // runlist, instance, TLB, and IRQ paths before thawing `instance` and `root` pins.
        unsafe {
            let w = self.work_mut()?;
            if let Some(pin) = w.instance_pin.take() {
                if let Err((e, pin)) = w
                    .instance
                    .as_mut()
                    .ok_or(Error::State)?
                    .thaw_after_gpu_quiescence(pin)
                {
                    w.instance_pin = Some(pin);
                    return Err(Error::Instance(e));
                }
            }
            if let Some(pins) = w.root_pins.take() {
                if let Err(e) = w
                    .root
                    .as_mut()
                    .ok_or(Error::State)?
                    .thaw_after_gpu_quiescence(pins)
                {
                    w.root_pins = Some(e.pins);
                    return Err(Error::Tables(e.error));
                }
            }
            let manager = w.buffers.as_mut().ok_or(Error::State)?;
            for slot in &mut w.pins {
                if let Some(pin) = slot.take() {
                    if let Err(e) = manager.unpin(pin) {
                        *slot = Some(e.pin);
                        return Err(Error::Dma(e.error));
                    }
                }
            }
            w.phase = Phase::Writable;
            Ok(())
        }
    }
    pub fn close(&mut self) -> Result<(), Error> {
        let Some(mut pointer) = self.pointer else {
            return Ok(());
        };
        // SAFETY: While `self.pointer` is `Some`, `&mut self` grants exclusive access to the
        // initialized `Workspace` allocation.
        let w = unsafe { pointer.as_mut() };
        if w.phase == Phase::Frozen
            || w.root_pins.is_some()
            || w.instance_pin.is_some()
            || w.pins.iter().any(Option::is_some)
        {
            return Err(Error::State);
        }
        w.phase = Phase::Closing;
        if let Some(instance) = w.instance.as_mut() {
            instance.close().map_err(Error::Instance)?;
        }
        w.instance = None;
        if let Some(root) = w.root.as_mut() {
            root.drain_and_close().map_err(Error::Tables)?;
        }
        w.root = None;
        if let Some(manager) = w.buffers.as_mut() {
            for slot in &mut w.handles {
                if let Some(h) = *slot {
                    manager.free(h).map_err(Error::Dma)?;
                    *slot = None;
                }
            }
            manager.release_all().map_err(Error::Dma)?;
            manager
                .backend_mut_if_empty()
                .map_err(Error::Dma)?
                .close_in_place()
                .map_err(Error::Backend)?;
        }
        w.buffers = None;
        if let Some(pending) = w.pending.as_mut() {
            pending.close_in_place().map_err(Error::Backend)?;
        }
        w.pending = None;
        let gpu = w.gpu.take().ok_or(Error::State)?;
        // SAFETY: Every child resource inside `Workspace` was closed and cleared to `None` above,
        // `w` is no longer used, and `pointer` was allocated by `nv_rs_clock_store_alloc`.
        let code = unsafe { nv_rs_clock_store_free(pointer.as_ptr().cast()) };
        if code != 0 {
            // SAFETY: `nv_rs_clock_store_free` returned an error without freeing `pointer`, so
            // `Workspace` remains valid and `gpu` is restored for a later retry.
            unsafe { pointer.as_mut() }.gpu = Some(gpu);
            return Err(Error::Gpu(code));
        }
        self.pointer = None;
        let mut gpu = gpu;
        // SAFETY: `gpu` was moved out via `take()`, the `Workspace` allocation has been freed
        // and `self.pointer` cleared to `None`, so `gpu` is dropped exactly once here.
        unsafe { ManuallyDrop::drop(&mut gpu) };
        Ok(())
    }
}
impl Drop for SmallVm {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
