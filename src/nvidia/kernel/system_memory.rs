//! One RM SystemMemory resource backed by the real Linux DMA adapter.
//! GPU readiness is queried through an owned lifetime guard, never a stored
//! shared reference into storage that C close/remove may mutate or free.
use crate::dma::LinuxDma;
use core::{ffi::c_void, mem::ManuallyDrop};
use nv_rs_abi::{NvStatus, RmAlloc};
use nv_rs_core::{
    dma::{self, Constraints, Manager, Pin, PinKind},
    system_memory::{Descriptor, Params, Policy, SystemMemory},
};

/// An owning GPU-state lease, acquired atomically against GPU close/removal.
/// Implementations may not use a borrowed &KernelGpu surviving C mutable FFI.
/// close() must retain its lease on failure and never report a prepared GPU as
/// hardware-ready. A raw pointer alone cannot implement this ownership contract.
pub trait GpuLifetime {
    fn hardware_ready(&self) -> bool;
    fn close(&mut self) -> Result<(), NvStatus>;
}

pub struct KernelSystemMemory<G: GpuLifetime> {
    pool: Option<SystemMemory<LinuxDma, 1>>,
    pending_backend: Option<LinuxDma>,
    // Accidental owner drop must retain GPU storage rather than release its
    // lifetime lease while leaked DMA backing can still reference the device.
    gpu: ManuallyDrop<G>,
    root: u32,
    parent: u32,
    object: u32,
    policy: Policy,
    dma_closed: bool,
    closed: bool,
}
pub struct PrepareFailure<G: GpuLifetime> {
    pub error: i32,
    /// Contains the GPU lease and any acquired DMA context; call close/retry.
    pub owner: KernelSystemMemory<G>,
}
fn dma_status(error: dma::Error) -> NvStatus {
    match error {
        dma::Error::Busy => NvStatus::STATE_IN_USE,
        dma::Error::InvalidConstraints | dma::Error::InvalidRequest => NvStatus::INVALID_ARGUMENT,
        _ => NvStatus(0x40),
    }
}
impl<G: GpuLifetime> KernelSystemMemory<G> {
    /// # Safety
    /// gpu is a real owning state lease and pci is the same live driver-owned
    /// device. The caller holds the GPU/RM lifetime lock across this call and
    /// all owner operations. Namespace and policy facts come from validated RM
    /// objects, authenticated caller state and actual HAL/DMA capabilities.
    /// No pointer or policy field comes directly from user memory.
    pub unsafe fn prepare(
        pci: *mut c_void,
        gpu: G,
        root: u32,
        parent: u32,
        object: u32,
        mut policy: Policy,
        constraints: Constraints,
    ) -> Result<Self, PrepareFailure<G>> {
        // SAFETY: Caller upholds the `# Safety` contract above (`pci` is a live owned PCI token
        // retained across `LinuxDma::from_owned_pci`), and null/zero arguments are rejected below.
        unsafe {
            // Never accept a caller's assertion that hardware is ready.
            policy.ready = false;
            let mut owner = Self {
                pool: None,
                pending_backend: None,
                gpu: ManuallyDrop::new(gpu),
                root,
                parent,
                object,
                policy,
                dma_closed: false,
                closed: false,
            };
            if pci.is_null()
                || root == 0
                || parent == 0
                || object == 0
                || object == root
                || object == parent
            {
                return Err(PrepareFailure { error: -22, owner });
            }
            if constraints.validate().is_err() {
                return Err(PrepareFailure { error: -22, owner });
            }
            let backend = match LinuxDma::from_owned_pci(pci, u32::from(constraints.dma_bits)) {
                Ok(backend) => backend,
                Err(error) => {
                    return Err(PrepareFailure {
                        error: error.0,
                        owner,
                    })
                }
            };
            match Manager::new_retaining(backend, constraints) {
                Ok(manager) => owner.pool = Some(SystemMemory::new(manager)),
                Err((_, backend)) => {
                    owner.pending_backend = Some(backend);
                    return Err(PrepareFailure { error: -12, owner });
                }
            }
            Ok(owner)
        }
    }
    fn validate(&self, root: u32, parent: u32, object: u32) -> Result<(), NvStatus> {
        if self.closed || self.dma_closed {
            return Err(NvStatus(0x40));
        }
        if root != self.root {
            return Err(NvStatus(0x23));
        }
        if parent != self.parent {
            return Err(NvStatus(0x36));
        }
        if object != self.object {
            return Err(NvStatus(0x34));
        }
        Ok(())
    }
    /// Request and nested parameters are copied kernel buffers. The enclosing
    /// RM layer resolves/generated IDs and authenticates the namespace first.
    pub fn allocate(&mut self, request: &mut RmAlloc, bytes: &mut [u8]) -> NvStatus {
        let result = (|| {
            self.validate(request.h_root, request.h_parent, request.h_new)?;
            if request.class != 0x3e {
                return Err(NvStatus::INVALID_CLASS);
            }
            if request.flags != 0 || request.rights != 0 {
                return Err(NvStatus::NOT_SUPPORTED);
            }
            if request.params_size != 128 || bytes.len() != 128 {
                return Err(NvStatus::INVALID_ARGUMENT);
            }
            if request.params == 0 {
                return Err(NvStatus::INVALID_ARGUMENT);
            }
            let mut policy = self.policy;
            policy.ready = self.gpu.hardware_ready();
            if !policy.ready {
                return Err(NvStatus(0x40));
            }
            let mut params = Params([0; 128]);
            nv_rs_core::le::idx::copy(&mut params.0, bytes);
            let pool = self.pool.as_mut().ok_or(NvStatus(0x40))?;
            let result = pool.allocate(self.root, self.parent, self.object, &mut params, policy);
            nv_rs_core::le::idx::copy(bytes, &params.0);
            // Retained failed DMA handles remain in the owned pool. close()
            // drains them even if allocation failed before descriptor publish.
            result.map(|_| ()).map_err(|failure| failure.status)
        })();
        let status = result.err().unwrap_or(NvStatus::OK);
        request.status = status.0;
        status
    }
    pub fn descriptor(&self) -> Option<Descriptor> {
        if self.closed || !self.gpu.hardware_ready() {
            return None;
        }
        self.pool.as_ref()?.descriptor(self.root, self.object)
    }
    pub fn pin(&mut self, kind: PinKind) -> Result<Pin, NvStatus> {
        self.validate(self.root, self.parent, self.object)?;
        if !self.gpu.hardware_ready() {
            return Err(NvStatus(0x40));
        }
        self.pool
            .as_mut()
            .ok_or(NvStatus(0x40))?
            .pin(self.root, self.object, kind)
    }
    /// # Safety
    /// The actual GPU mapping/work represented by pin has been withdrawn and
    /// completed. CPU/DMA barriers alone are not proof of GPU quiescence.
    pub unsafe fn unpin_after_gpu_quiescence(&mut self, pin: Pin) -> Result<(), dma::PinFailure> {
        match self.pool.as_mut() {
            Some(pool) => pool.unpin(pin),
            None => Err(dma::PinFailure {
                error: dma::Error::Stale,
                pin,
            }),
        }
    }
    pub fn sync_for_device(&mut self, offset: u64, bytes: u64) -> Result<(), NvStatus> {
        if self.closed || !self.gpu.hardware_ready() {
            return Err(NvStatus(0x40));
        }
        self.pool.as_mut().ok_or(NvStatus(0x40))?.sync_for_device(
            self.root,
            self.object,
            offset,
            bytes,
        )
    }
    pub fn sync_for_cpu(&mut self, offset: u64, bytes: u64) -> Result<(), NvStatus> {
        if self.closed || !self.gpu.hardware_ready() {
            return Err(NvStatus(0x40));
        }
        self.pool.as_mut().ok_or(NvStatus(0x40))?.sync_for_cpu(
            self.root,
            self.object,
            offset,
            bytes,
        )
    }
    pub fn close(&mut self) -> Result<(), NvStatus> {
        if self.closed {
            return Err(NvStatus(0x40));
        }
        if !self.dma_closed {
            if let Some(pool) = self.pool.as_mut() {
                pool.close()?;
                pool.backend_mut_if_empty()
                    .map_err(dma_status)?
                    .close_in_place()
                    .map_err(|_| NvStatus(0x40))?;
            }
            if let Some(backend) = self.pending_backend.as_mut() {
                backend.close_in_place().map_err(|_| NvStatus(0x40))?;
            }
            self.pool = None;
            self.pending_backend = None;
            self.dma_closed = true;
        }
        self.gpu.close()?;
        self.closed = true;
        // SAFETY: All DMA resources and `self.gpu.close()` succeeded above, and `self.closed` is
        // set to `true` so `self.gpu` will never be accessed or dropped again.
        unsafe {
            ManuallyDrop::drop(&mut self.gpu);
        }
        Ok(())
    }
}
