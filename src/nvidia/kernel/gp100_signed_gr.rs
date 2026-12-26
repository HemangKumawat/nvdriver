//! Opt-in start of a GP100's graphics engine with signed firmware (module parameter
//! `gp100_signed_gr`, default 0).
//!
//! The pre-GSP path asks FECS for a context size without ever starting it. What starts it is
//! `nv_rs_core::gpu::gp100_secure_boot`: the high-secure ACR on the PMU protects a region of video
//! memory that holds the firmware of FECS, GPCCS and the PMU, and the PMU's loads the other two out
//! of it. So far this module only gets that firmware together ([`request`]) and checks it.
//!
//! The firmware is that of driver 580.178.04 in `gp100.fw` ([`Records`]). Two files come from
//! linux-firmware's `nvidia/gp100`: the ACR's bootloader and its unload image, which releases the
//! region again (stock divergence SD-262).
use crate::{
    devinit_bringup::HeapBuf,
    firmware_pack::{FirmwareFile, LoadedPack},
    ga10x_gsp::Heap,
};
use core::ffi::{c_void, CStr};
use nv_rs_core::gpu::{
    firmware_pack::Pack,
    firmware_unpack::{self, Workspace},
    gp100_acr::{AcrFirmware, LoadRecords},
    gp100_gr_init,
    gr_netlist::{self, Netlist},
    wpr_blob,
};
use nv_rs_core::le::idx;

unsafe extern "C" {
    fn nv_rs_gp100_signed_gr() -> bool;
    fn nv_rs_bringup_note(pci: *mut c_void, code: u32, value: u32);
    fn nv_rs_legacy_fw_log(pci: *mut c_void, what: *const u8, err: i32);
    fn nv_rs_boot_input_sha256(buffer: *const c_void, bytes: usize, out: *mut [u8; 32]) -> i32;
}

/// What failed before the signed start wrote a register, a [`Prepare`] value, then the errno.
const NOTE_PREPARE_STEP: u32 = 0x4c47_0301;
const NOTE_PREPARE_ERROR: u32 = 0x4c47_0302;

/// The numbers are those of the first code that started a Tesla P100 this way, so that logs stay
/// comparable. The gaps are steps this module does not have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
enum Prepare {
    /// PGRAPH's register list in the netlist is missing, or names other registers.
    NonContextList = 7,
    LoadFirmware = 9,
    UnloadFirmware = 11,
    /// `gp100.fw` is missing or no container, or an older one without the graphics records.
    Pack = 15,
    AcrRecords = 16,
    Netlist = 17,
    /// A record of `gp100.fw` differs from its SHA-256, or the SHA-256 could not be computed.
    Checksum = 20,
    BootloaderFile = 0x100,
    UnloadFile = 0x101,
}

type Failed = (Prepare, i32);

/// The error number of [`Prepare::Checksum`] when a record is damaged.
const DAMAGED: i32 = -22;

const ACR_BOOTLOADER: &CStr = c"nvidia/gp100/acr/bl.bin";
const ACR_UNLOAD: &CStr = c"nvidia/gp100/acr/ucode_unload.bin";

/// The ACR's load image in `gp100.fw`: descriptor and size of the image, its layout, the production
/// and the debug signature, the patch location and the signature index.
const ACR_RECORDS: [(u32, usize); 6] = [
    (0x114_fb60, 0x3000),
    (0x114_fb78, 0x24),
    (0x114_fc50, 0x10),
    (0x114_fc68, 0x10),
    (0x114_fc80, 4),
    (0x114_fc98, 4),
];
const ACR_BYTES: usize = 0x304c;
/// Room for the decoded netlist.
const NETLIST_BYTES: usize = 0x2_0000;
/// Room for a decoded record of the region; the largest is the PMU's image with 0x2d000 bytes.
const REGION_RECORD_BYTES: usize = 0x4_0000;
/// The netlist region `sw_non_ctx_load`.
const REGION_NONCTX: u32 = 6;

/// The records of `gp100.fw` that are used decoded.
struct Records {
    /// [`ACR_RECORDS`] one after the other.
    acr: HeapBuf,
    netlist: HeapBuf,
}

impl Records {
    #[inline(never)]
    fn decode(pack: &Pack<'_>) -> Result<Self, Failed> {
        // SAFETY: all-zero is a valid `Workspace`, which says so itself.
        let workspace = unsafe { Heap::<Workspace>::zeroed() };
        let mut workspace = workspace.ok_or((Prepare::AcrRecords, -12))?;
        let mut acr = HeapBuf::alloc(ACR_BYTES).ok_or((Prepare::AcrRecords, -12))?;
        let mut rest = acr.as_mut_slice();
        for &(descriptor, size) in &ACR_RECORDS {
            let (output, tail) = rest
                .split_at_mut_checked(size)
                .ok_or((Prepare::AcrRecords, -22))?;
            decode(pack, descriptor, output, workspace.get())
                .map_err(|error| (Prepare::AcrRecords, error))?;
            rest = tail;
        }
        let record = pack.descriptor(wpr_blob::GP100_NETLIST);
        let size = record.map_or(0, |record| record.header.decoded_size as usize);
        if size == 0 || size > NETLIST_BYTES {
            return Err((Prepare::Netlist, -22));
        }
        let mut netlist = HeapBuf::alloc(size).ok_or((Prepare::Netlist, -12))?;
        let output = netlist.as_mut_slice();
        decode(pack, wpr_blob::GP100_NETLIST, output, workspace.get())
            .map_err(|error| (Prepare::Netlist, error))?;
        Ok(Self { acr, netlist })
    }

    fn acr(&self) -> LoadRecords<'_> {
        let mut rest = self.acr.as_slice();
        let mut next = |index: usize| {
            let (record, tail) = rest.split_at(ACR_RECORDS[index].1);
            rest = tail;
            record
        };
        LoadRecords {
            image: next(0),
            layout: next(1),
            production: next(2),
            debug: next(3),
            patch_location: next(4),
            signature_index: next(5),
        }
    }

    /// One of the netlist's register lists; empty when it is not there.
    fn list(&self, id: u32) -> &[u8] {
        let bytes = self.netlist.as_slice();
        let limits = gr_netlist::Limits {
            max_bytes: bytes.len(),
            max_regions: 4096,
        };
        let netlist = Netlist::parse(bytes, limits).ok();
        let region = netlist.and_then(|netlist| netlist.get(id));
        region.map_or(&[], |region| region.bytes)
    }
}

/// Unpacks the records of the region once; the netlist is unpacked already. A checksum covers the
/// stored bytes, not the header that says how to unpack them.
#[inline(never)]
fn unpack_region_records(pack: &Pack<'_>) -> Result<(), i32> {
    // SAFETY: all-zero is a valid `Workspace`, which says so itself.
    let mut workspace = unsafe { Heap::<Workspace>::zeroed() }.ok_or(-12)?;
    let mut scratch = HeapBuf::alloc(REGION_RECORD_BYTES).ok_or(-12)?;
    let [_netlist, records @ ..] = &wpr_blob::GP100_IMAGE_RECORDS;
    for &descriptor in records {
        let record = pack.descriptor(descriptor).ok_or(-2)?;
        let size = record.header.decoded_size as usize;
        let output = scratch.as_mut_slice().get_mut(..size).ok_or(-22)?;
        decode(pack, descriptor, output, workspace.get())?;
    }
    Ok(())
}

/// Decodes a record of exactly the size of `output`.
#[inline(never)]
fn decode(
    pack: &Pack<'_>,
    descriptor: u32,
    output: &mut [u8],
    workspace: &mut Workspace,
) -> Result<(), i32> {
    let record = pack.descriptor(descriptor).ok_or(-2)?;
    let size = output.len();
    if record.header.decoded_size as usize != size {
        return Err(-22);
    }
    let limits = firmware_unpack::Limits {
        max_output: size,
        max_blocks: 4096,
        max_symbols: 1 << 24,
    };
    match firmware_unpack::unpack(record.header, record.stored, output, workspace, limits) {
        Ok(decoded) if decoded.bytes() == size => Ok(()),
        _ => Err(-22),
    }
}

/// Compares every record a start uses with the SHA-256 the extractor wrote for it. What reads the
/// records later would not notice each damage, a changed value in the netlist for one.
#[inline(never)]
fn compare_checksums(pack: &Pack<'_>) -> Result<(), Failed> {
    let acr = ACR_RECORDS.iter().map(|&(descriptor, _)| descriptor);
    for descriptor in acr.chain(wpr_blob::GP100_IMAGE_RECORDS) {
        // The caller knows that the image's records are there.
        let record = pack.descriptor(descriptor);
        let record = record.ok_or((Prepare::AcrRecords, -2))?;
        let (stored, mut sha256) = (record.stored, [0; 32]);
        // SAFETY: the bytes stay as they are while `pack` is borrowed, `sha256` is a local, and
        // `collect` runs in process context.
        let error = unsafe {
            nv_rs_boot_input_sha256(stored.as_ptr().cast(), stored.len(), &mut sha256)
        };
        if error != 0 {
            return Err((Prepare::Checksum, error));
        }
        if !idx::eq(&sha256, record.stored_sha256) {
            return Err((Prepare::Checksum, DAMAGED));
        }
    }
    Ok(())
}

/// Whether the module parameter `gp100_signed_gr` is on.
pub(super) fn enabled() -> bool {
    // SAFETY: gpu_owner.c returns a read-only (0400) module parameter; no argument, no state.
    unsafe { nv_rs_gp100_signed_gr() }
}

/// Whether the start may run on the board with PCI device id `device`: only the Tesla P100 PCIe
/// 16 GB has run it. The 12 GB and SXM2 boards have the same chip. On any other board it says so in
/// the log, and the caller takes the path of the parameter's value 0.
pub(super) fn board_tested(pci: *mut c_void, device: u16) -> bool {
    let tested = device == 0x15f8;
    if !tested {
        let what = c"gp100_signed_gr: not tested on this board, starting without it";
        log(pci, what, -95);
    }
    tested
}

/// The firmware of one start. Holding it needs no register access.
pub(super) struct Firmware {
    records: Records,
    bootloader: FirmwareFile,
    unload: FirmwareFile,
}

impl Firmware {
    #[inline(never)]
    fn load_acr(&self) -> Result<AcrFirmware<'_>, Failed> {
        AcrFirmware::from_records(&self.records.acr(), self.bootloader.bytes())
            .map_err(|_| (Prepare::LoadFirmware, -22))
    }

    #[inline(never)]
    fn unload_acr(&self) -> Result<AcrFirmware<'_>, Failed> {
        AcrFirmware::parse(self.unload.bytes(), self.bootloader.bytes())
            .map_err(|_| (Prepare::UnloadFirmware, -22))
    }

    /// PGRAPH's registers outside a context.
    fn sw_nonctx(&self) -> &[u8] {
        self.records.list(REGION_NONCTX)
    }
}

fn log(pci: *mut c_void, what: &CStr, error: i32) {
    // SAFETY: a NUL-terminated string and the token of the adapter the caller holds.
    unsafe { nv_rs_legacy_fw_log(pci, what.as_ptr().cast(), error) };
}

/// Notes and logs what failed before the signed start wrote a register.
fn report(pci: *mut c_void, (step, error): Failed) -> i32 {
    // SAFETY: the callers pass the token of the adapter they hold.
    unsafe {
        nv_rs_bringup_note(pci, NOTE_PREPARE_STEP, step as u32);
        nv_rs_bringup_note(pci, NOTE_PREPARE_ERROR, error as u32);
    }
    let what = match step {
        // Its log line is out already.
        Prepare::Pack => return error,
        Prepare::Checksum if error == DAMAGED => {
            c"gp100_signed_gr: nvidia-rs/580.178.04/gp100.fw is damaged, a record does not match its checksum; extract it again (docs/INSTALL.md)"
        }
        Prepare::Checksum => {
            c"gp100_signed_gr: nvidia-rs/580.178.04/gp100.fw was not checked, the kernel computed no SHA-256 (CONFIG_CRYPTO_SHA256)"
        }
        Prepare::AcrRecords | Prepare::Netlist | Prepare::NonContextList => {
            c"gp100_signed_gr: nvidia-rs/580.178.04/gp100.fw lacks a usable record of the signed graphics start; extract it again (docs/INSTALL.md)"
        }
        Prepare::BootloaderFile => {
            c"gp100_signed_gr: nvidia/gp100/acr/bl.bin did not load; install linux-firmware's files for GP100"
        }
        Prepare::UnloadFile => {
            c"gp100_signed_gr: nvidia/gp100/acr/ucode_unload.bin did not load; install linux-firmware's files for GP100"
        }
        Prepare::LoadFirmware => {
            c"gp100_signed_gr: nvidia/gp100/acr/bl.bin or the ACR in gp100.fw is not usable"
        }
        Prepare::UnloadFirmware => {
            c"gp100_signed_gr: nvidia/gp100/acr/ucode_unload.bin is not usable"
        }
    };
    log(pci, what, error);
    error
}

/// Requests every firmware file and checks what a start uses of them, so that a missing or damaged
/// one fails the open before the card is set up. `pack` is the caller's `gp100.fw`, or the errno
/// that kept it from loading, which the caller has logged.
/// # Safety
/// `pci` is the live adapter token of the calling owner, which is in sleepable process context
/// without spinlocks held.
pub(super) unsafe fn request(
    pci: *mut c_void,
    pack: Result<&LoadedPack, i32>,
) -> Result<Firmware, i32> {
    // SAFETY: the caller's contract.
    unsafe { collect(pci, pack) }.map_err(|failed| report(pci, failed))
}

/// # Safety
/// As [`request`].
#[inline(never)]
unsafe fn collect(pci: *mut c_void, pack: Result<&LoadedPack, i32>) -> Result<Firmware, Failed> {
    let pack = pack.map_err(|error| (Prepare::Pack, error))?;
    let damaged = (Prepare::Checksum, DAMAGED);
    let pack = pack.pack().map_err(|_| damaged)?;
    let old = wpr_blob::Error::Unsupported(wpr_blob::Unsupported::Gp100GraphicsRecords);
    match wpr_blob::gp100_scratch_bytes(&pack) {
        Ok(_) => {}
        Err(error) if error == old => {
            // SAFETY: the text is NUL-terminated by its definition; `pci` is the caller's token.
            unsafe { nv_rs_legacy_fw_log(pci, wpr_blob::GP100_OLD_PACK_LOG.as_ptr(), -22) };
            return Err((Prepare::Pack, -22));
        }
        Err(_) => return Err(damaged),
    }
    compare_checksums(&pack)?;
    wpr_blob::check_gp100_stored_records(&pack).map_err(|_| (Prepare::AcrRecords, -22))?;
    let records = Records::decode(&pack)?;
    unpack_region_records(&pack).map_err(|error| (Prepare::AcrRecords, error))?;
    let file = |step, name: &CStr| {
        // SAFETY: the caller's contract; the name is NUL-terminated.
        unsafe { FirmwareFile::request(pci, name.as_ptr().cast()) }
            .map_err(|error| (step, error.errno()))
    };
    let firmware = Firmware {
        records,
        bootloader: file(Prepare::BootloaderFile, ACR_BOOTLOADER)?,
        unload: file(Prepare::UnloadFile, ACR_UNLOAD)?,
    };
    if !gp100_gr_init::sw_nonctx_ok(firmware.sw_nonctx()) {
        return Err((Prepare::NonContextList, -22));
    }
    firmware.load_acr()?;
    firmware.unload_acr()?;
    Ok(firmware)
}

/// The files passed the checks, and the start goes on as without the parameter.
pub(super) fn log_not_started(pci: *mut c_void) {
    let what = c"gp100_signed_gr: every firmware file is there and passed its checks; this version does not start FECS and GPCCS yet";
    log(pci, what, -95);
}

#[cfg(test)]
#[path = "gp100_signed_gr_tests.rs"]
pub(crate) mod tests;
