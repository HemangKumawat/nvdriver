//! GSP-RM saves itself to system memory for a sleep and goes on from there (580 GSP ABI, GPUs that boot through FSP, and
//! Turing, where Booter saves WPR2 and loads it again).
//! The formats are in `nv_rs_core::gpu::gsp_sleep`.
use super::*;
use nv_rs_core::gpu::gsp_sleep;

impl Radix3 {
    /// Zeroed system memory that GSP-RM may write, under a radix3 table.
    fn alloc_save_area(pci: *mut c_void, bytes: u64) -> Result<Self, i32> {
        let (mut addr, mut handle) = (0u64, ptr::null_mut());
        // SAFETY: `pci` is the live adapter handle; a null image asks for zeroed pages.
        let rc = unsafe { nv_rs_gsp_radix3_alloc(pci, ptr::null(), bytes as usize, &mut addr, &mut handle) };
        if rc != 0 {
            return Err(rc);
        }
        Ok(Self { addr, bytes, handle })
    }

    fn page(&self, index: u64) -> u64 {
        // SAFETY: `handle` is null or a live table of this type.
        unsafe { nv_rs_gsp_radix3_page(self.handle, index as usize) }
    }
}

/// The system memory a sleep needs besides that for the clients' video memory.
#[derive(Clone, Copy)]
pub(crate) struct SaveArea {
    /// WPR2, under the table that `meta` points to.
    wpr: Radix3,
    /// GSP-RM's own video memory below WPR2, and the VGA workspace.
    heap: Radix3,
    /// `GspFwSRMeta`.
    meta: DmaBuf,
    /// GSP-RM was told about `heap`, so that stays until the teardown.
    heap_registered: bool,
    /// Saved for a hibernation, not for a suspend.
    hibernate: bool,
}

impl SaveArea {
    pub(super) fn free(&mut self, dma: &mut LinuxDma) {
        self.wpr.free();
        self.heap.free();
        self.heap_registered = false;
        self.meta.free(dma);
    }

    pub(super) fn abandon_pci(&mut self) {
        self.wpr.abandon_pci();
        self.heap.abandon_pci();
    }
}

/// The bytes of the `ALLOC_MEMORY` message for a list of `pages` pages.
fn heap_list_bytes(pages: u64) -> usize {
    nv_rs_core::gpu::gsp_rpc::AllocMemoryHeader::wire_header_bytes() + pages as usize * 8
}

/// Memory for one [`Ga10xGsp::sleep_register_heap`]: the page list, then the message.
pub(crate) struct HeapRequest(Bytes);

impl Ga10xGsp {
    /// A whole sleep, with the programs' memory.
    pub(crate) fn sleep_supported(&self) -> bool {
        self.saves_itself() && !self.turing()
    }

    /// GSP-RM can save itself and boot from there. On Turing only the self-test uses it so far.
    fn saves_itself(&self) -> bool {
        !self.gmc
            && (self.turing() || fsp::boots_through_cot(self.fw_family))
            && !fw::is_zero_fb_family(self.fw_family)
    }

    /// Allocates the save area. GSP-RM's own video memory begins at `heap_end`; `comptag_bytes` is
    /// the size of its compression backing store.
    #[inline(never)]
    pub(crate) fn sleep_prepare(&mut self, heap_end: u64, comptag_bytes: u64) -> Result<(), i32> {
        if !self.saves_itself() {
            return Err(EOPNOTSUPP);
        }
        let mut page = Bytes::zeroed(gsp_sleep::SR_META_BYTES)?;
        let page = page.get();
        for off in (0..page.len()).step_by(4) {
            let word = self.wpr_meta.try_rd32(&self.dma, off as u64)?;
            fw::wr32(page, off, word).map_err(fw_errno)?;
        }
        // on Turing the driver chose the layout at the boot, so its `GspFwWprMeta` has the offsets
        if !self.turing() {
            let [non_wpr_heap, frts] = self.wpr_offsets;
            gsp_sleep::set_layout_offsets(page, non_wpr_heap, frts);
        }
        let [non_wpr_heap, frts] = [0x60, 0x98].map(|at| fw::rd64(page, at).unwrap_or(0));
        let sizes = gsp_sleep::save_area_bytes(page).zip(gsp_sleep::heap_bytes(page, heap_end));
        self.note(
            b"sleep: non-WPR heap, FRTS, WPR2 bytes to save, heap bytes to save\0",
            non_wpr_heap,
            frts,
            sizes.map_or(0, |s| s.0),
            sizes.map_or(0, |s| s.1),
        );
        let (wpr, heap) = sizes.ok_or(EINVAL)?;
        let heap = heap.checked_add(fw::align_up(comptag_bytes, GSP_PAGE)).ok_or(EINVAL)?;
        if fw::rpc_records(heap_list_bytes(heap.div_ceil(GSP_PAGE)), RPC_ABI) > fw::RPC_LARGE_MAX_RECORDS {
            return Err(E2BIG);
        }
        let flags = page[0xf1];
        let out: &mut [u8; gsp_sleep::SR_META_BYTES] = page.try_into().map_err(|_| EINVAL)?;
        // As in stock, the area for GSP-RM's own video memory stays for as long as GSP-RM knows it from an earlier save;
        // the rest is of use for one resume only (`kgspFreeSuspendResumeData_TU102`).
        let known = self.save.heap.bytes == heap;
        if self.save.wpr.bytes != wpr {
            self.save.wpr.free();
        }
        self.save.meta.free(&mut self.dma);
        if !known {
            self.save.heap.free();
        }
        let allocated = self.sleep_allocate(wpr, heap, flags, out);
        if allocated.is_err() {
            self.save.wpr.free();
            self.save.meta.free(&mut self.dma);
            if !known {
                self.save.heap.free();
            }
        }
        allocated
    }

    /// After a sleep, also one without a save: frees what [`Self::sleep_prepare`] allocated and GSP-RM does not know.
    pub(crate) fn sleep_release(&mut self) {
        self.save.wpr.free();
        self.save.meta.free(&mut self.dma);
        if !self.save.heap_registered {
            self.save.heap.free();
        }
    }

    fn sleep_allocate(
        &mut self,
        wpr: u64,
        heap: u64,
        flags: u8,
        meta: &mut [u8; gsp_sleep::SR_META_BYTES],
    ) -> Result<(), i32> {
        if self.save.wpr.bytes != wpr {
            self.save.wpr = Radix3::alloc_save_area(self.pci, wpr)?;
        }
        if self.save.heap.bytes != heap {
            self.save.heap = Radix3::alloc_save_area(self.pci, heap)?;
        }
        self.save.meta.alloc_into(&mut self.dma, GSP_PAGE)?;
        gsp_sleep::write_sr_meta(meta, self.save.wpr.addr(), wpr, flags);
        self.save.meta.write(&mut self.dma, 0, meta)
    }

    /// For the save area that [`Self::sleep_prepare`] allocated.
    pub(crate) fn sleep_heap_request(&self) -> Result<HeapRequest, i32> {
        let pages = self.save.heap.pages();
        let message = heap_list_bytes(pages).max(fw::MAX_ELEMENT_BYTES);
        Bytes::zeroed(pages as usize * 8 + message).map(HeapRequest)
    }

    /// `ALLOC_MEMORY` of the save area for GSP-RM's own video memory as the object `memory`; the RM status. Allocates
    /// no memory: it runs in the suspend callback too.
    #[inline(never)]
    pub(crate) fn sleep_register_heap(
        &mut self,
        client: u32,
        parent: u32,
        memory: u32,
        request: &mut HeapRequest,
    ) -> Result<u32, i32> {
        use nv_rs_core::gpu::gsp_rpc::{func, AllocMemoryHeader};
        let pages = self.save.heap.pages();
        let len = heap_list_bytes(pages);
        // nothing prepared, or a request for another save area
        if self.save.meta.addr() == 0 || request.0.get().len() != pages as usize * 8 + len.max(fw::MAX_ELEMENT_BYTES) {
            return Err(EINVAL);
        }
        let (list, buf) = request.0.get().split_at_mut(pages as usize * 8);
        // SAFETY: the allocation is 8-byte aligned kernel memory, initialized, and starts with `pages` words.
        let list = unsafe { core::slice::from_raw_parts_mut(list.as_mut_ptr().cast::<u64>(), pages as usize) };
        for (index, slot) in list.iter_mut().enumerate() {
            *slot = self.save.heap.page(index as u64);
        }
        let header = AllocMemoryHeader {
            client,
            device: parent,
            memory,
            class: 0x81,        // NV01_MEMORY_LIST_SYSTEM
            flags: 0x4000_0010, // MAPPING_NO_MAP, COHERENCY_UNCACHED, LOCATION_PCI, PHYSICALITY_NONCONTIGUOUS
            pte_adjust: 0,
            format: 0,
            length: self.save.heap.bytes,
            page_count: pages as u32,
        };
        header.encode(list, buf).map_err(|_| E2BIG)?;
        self.save.heap_registered = true; // also when the reply is lost
        self.rpc_inplace(func::ALLOC_MEMORY, buf, len).map(|(status, _)| status)
    }

    fn core_halted(&self) -> bool {
        let v = self.frd(GSP, RV + 0x388);
        v != u32::MAX && v & 0x10 != 0
    }

    /// After a resume that failed: whether the teardown has to ask GSP-RM to stop. On Turing the teardown resets the
    /// core itself, and GSP-RM that did not start answers no RPC (as after a failed `boot`).
    fn may_run(&self) -> bool {
        !self.turing() && !self.core_halted()
    }

    pub(crate) fn sleep_meta(&self) -> u64 {
        self.save.meta.addr()
    }

    /// What the next save is for.
    pub(crate) fn sleep_kind(&mut self, hibernate: bool) {
        self.save.hibernate = hibernate;
    }

    /// GSP-RM saves itself and stops.
    #[inline(never)]
    pub(crate) fn sleep_unload(&mut self) -> Result<(), i32> {
        let t0 = now_ns();
        let mut none = [0u8; 0];
        let reply = self.rpc(function::UNLOADING_GUEST_DRIVER, &gsp_sleep::unload_for_sleep(self.save.hibernate), &mut none);
        let suspended = poll_sleep(5_000_000, || self.frd(GSP, 0x040) == 0x8000_0000);
        let halted = if self.turing() {
            // `kgspTeardown_TU102` in `KGSP_UNLOAD_MODE_SR_SUSPEND`: Booter Unload saves WPR2. GSP-RM that did not
            // suspend is not saved; the teardown stops it (stock divergence SD-311).
            let meta = self.save.meta.addr();
            suspended && matches!(reply, Ok((0, _))) && self.wpr2_down([meta as u32, (meta >> 32) as u32])
        } else {
            poll_sleep(5_000_000, || self.core_halted())
        };
        self.note(
            b"sleep: GSP-RM unloaded (RPC result, suspended, halted, ms)\0",
            reply.map_or_else(|e| e as u64, |(status, _)| u64::from(status)),
            u64::from(suspended),
            u64::from(halted),
            (now_ns() - t0) / 1_000_000,
        );
        // a core that may still run gets the stop of the teardown
        self.running &= !halted;
        if halted && matches!(reply, Ok((0, _))) {
            Ok(())
        } else {
            self.dump(b"sleep: GSP-RM did not save itself\0");
            Err(EIO)
        }
    }

    /// After a sleep that kept this GSP-RM: powering the GPU on started a new generation of its DMA (`suspend_gen`). The
    /// next teardown refuses to turn bus mastering off for another generation than its own, and quarantines the GPU.
    pub(crate) fn sleep_adopt_dma_generation(&mut self) {
        // SAFETY: `pci` is the live adapter handle of this transport.
        self.suspend_gen = unsafe { crate::pci::nv_rs_pci_suspend_dma_gen(self.pci) };
    }

    /// Boots GSP-RM from the save area. It restores its queues and objects itself: no init RPC is sent
    /// (`kgspBootstrap_GH100` and `kgspBootstrap_TU102` with `KGSP_BOOT_MODE_SR_RESUME`).
    #[inline(never)]
    pub(crate) fn sleep_resume(&mut self) -> Result<(), i32> {
        let t0 = now_ns();
        self.program_sysmem_flush(self.sysmem_flush.addr())?;
        let mut args = [0u8; 0x2c];
        for off in (0x20..args.len()).step_by(4) {
            fw::wr32(&mut args, off, self.rmargs.try_rd32(&self.dma, off as u64)?).map_err(fw_errno)?;
        }
        gsp_sleep::set_resume_args(&mut args, self.save.hibernate);
        for off in (0x20..args.len()).step_by(4) {
            self.rmargs.wr32(&self.dma, off as u64, fw::rd32(&args, off).map_err(fw_errno)?)?;
        }
        let booted = if self.turing() {
            // no FWSEC-FRTS, no reset into RISC-V and no LibOS address: Booter restores WPR2 and starts the core
            self.booter_load(self.save.meta.addr())
        } else {
            // the core is halted, so the boot firmware of the last boot is not read any more
            self.fmc.free(&mut self.dma);
            self.fmc_args.free(&mut self.dma);
            self.fsp_boot(self.save.meta.addr(), true)
        };
        if let Err(e) = booted {
            self.running = self.may_run();
            return Err(e);
        }
        self.running = true;
        let mut none = [0u8; 0];
        match self.wait(function::EVENT_GSP_INIT_DONE, u32::MAX, &mut none, INIT_DONE_TIMEOUT_MS) {
            Ok((0, _)) => {
                self.note(b"sleep: GSP-RM resumed (ms)\0", (now_ns() - t0) / 1_000_000, 0, 0, 0);
                Ok(())
            }
            r => {
                self.running = self.may_run();
                let (status, errno) = r.map_or_else(|e| (0, e), |(status, _)| (status, EIO));
                self.error(b"sleep: GSP-RM did not resume (status, errno)\0", u64::from(status), errno as u64, 0, 0);
                self.dump(b"sleep: resume failed\0");
                self.dump_libos_logs();
                Err(errno)
            }
        }
    }
}
