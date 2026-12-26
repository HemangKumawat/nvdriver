use super::*;
use crate::uvm_interface_ffi::sha256;
use core::{
    ptr,
    sync::atomic::{AtomicI32, Ordering},
};
use nv_rs_core::gpu::{
    firmware_pack::{MAGIC, VERSION},
    legacy_hal::chip::ChipId,
};

unsafe extern "C" {
    fn fixture_firmware_file_set(slot: u32, name: *const u8, data: *const u8, size: usize);
    safe fn fixture_firmware_held() -> u32;
    safe fn fixture_gp100_signed_gr_set(on: bool);
    safe fn fixture_legacy_fw_log_take() -> *const core::ffi::c_char;
}

/// Calls the closure when it is dropped, so also when a test panics.
pub(crate) struct Restore<F: Fn()>(pub(crate) F);

impl<F: Fn()> Drop for Restore<F> {
    fn drop(&mut self) {
        (self.0)()
    }
}

/// The log lines of this module since the last call.
pub(crate) fn log_lines() -> String {
    // SAFETY: a string that stays as it is until the next call.
    let lines = unsafe { CStr::from_ptr(fixture_legacy_fw_log_take()) };
    lines.to_str().unwrap().into()
}

/// The error of [`nv_rs_boot_input_sha256`], 0 when it works.
static NO_SHA256: AtomicI32 = AtomicI32::new(0);

/// Stands for the function of `gpu_owner.c`, which asks the kernel's crypto API.
#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_boot_input_sha256(
    buffer: *const c_void,
    bytes: usize,
    out: *mut [u8; 32],
) -> i32 {
    let error = NO_SHA256.load(Ordering::Relaxed);
    if error == 0 {
        // SAFETY: the caller passes `bytes` readable bytes and room for the result.
        unsafe { *out = sha256(core::slice::from_raw_parts(buffer.cast(), bytes)) };
    }
    error
}

/// The firmware files of one test, under the names the driver asks for. The contents are made up;
/// only the structure is that of the real files.
pub(crate) struct Files {
    pack: Vec<u8>,
    bootloader: Vec<u8>,
    unload: Vec<u8>,
}

fn words(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

/// A container with these records, stored as they are and with their checksums.
fn pack(records: &[(u32, Vec<u8>)]) -> Vec<u8> {
    pack_with(records, |_, stored| sha256(stored))
}

/// The same, with the checksum that `checksum` returns for a record's index and bytes.
fn pack_with(records: &[(u32, Vec<u8>)], checksum: impl Fn(usize, &[u8]) -> [u8; 32]) -> Vec<u8> {
    let count = records.len();
    let mut bytes = MAGIC.to_vec();
    bytes.extend(words(&[VERSION, count as u32]));
    bytes.extend([0; 32]);
    let mut at = (48 + 64 * count) as u32;
    for (index, (descriptor, stored)) in records.iter().enumerate() {
        let size = stored.len() as u32;
        bytes.extend(words(&[*descriptor, 0, 0, size, size, 0, at, 0]));
        bytes.extend(checksum(index, stored));
        at += size;
    }
    records.iter().for_each(|(_, stored)| bytes.extend(stored));
    bytes
}

/// `struct nvfw_hs_load_header`: code, data and one app of an image of 0x600 bytes or more.
const LOAD_HEADER: [u32; 9] = [0, 0x100, 0x200, 0x400, 1, 0x100, 0x100, 0, 0];

/// The records of the region that are not packed: the layouts of FECS and GPCCS, then the
/// signatures of [`FALCONS`].
fn stored_records() -> [u32; 5] {
    let [_, _, fecs, fecs_signature, _, gpccs, gpccs_signature, _, _, pmu_signature] =
        wpr_blob::GP100_IMAGE_RECORDS;
    [fecs, gpccs, fecs_signature, gpccs_signature, pmu_signature]
}

const FALCONS: [u32; 3] = [wpr_blob::FALCON_FECS, wpr_blob::FALCON_GPCCS, wpr_blob::FALCON_PMU];

/// `struct lsf_signature_v1` with nothing in it but the id of its Falcon.
fn signature(falcon: u32) -> Vec<u8> {
    let mut signature = [0; 48];
    signature[18] = falcon;
    words(&signature)
}

/// Every record a start needs. `register` is the only one of PGRAPH's register list.
fn records(register: u32) -> Vec<(u32, Vec<u8>)> {
    // Of the region's packed records only the checksums are looked at here, and that they unpack.
    // What is in them is checked when `wpr_blob` makes the region of them, and its tests do that.
    let region = wpr_blob::GP100_IMAGE_RECORDS.into_iter();
    let mut records: Vec<_> = region
        .map(|descriptor| (descriptor, words(&[descriptor; 48])))
        .collect();
    for (descriptor, size) in ACR_RECORDS {
        records.push((descriptor, vec![0; size]));
    }
    let mut set = |descriptor, bytes| {
        let record = records.iter_mut().find(|record| record.0 == descriptor);
        record.unwrap().1 = bytes;
    };
    let netlist = words(&[0, 1, REGION_NONCTX, 8, 20, register, 0]);
    set(wpr_blob::GP100_NETLIST, netlist);
    let [fecs, gpccs, signatures @ ..] = stored_records();
    set(fecs, vec![0; 24]);
    set(gpccs, vec![0; 24]);
    for (descriptor, falcon) in signatures.into_iter().zip(FALCONS) {
        set(descriptor, signature(falcon));
    }
    set(ACR_RECORDS[1].0, words(&LOAD_HEADER));
    set(ACR_RECORDS[4].0, words(&[0x200]));
    records
}

/// `struct nvfw_bin_hdr`, then the header, then the image.
fn container(header: &[u32], image: usize) -> Vec<u8> {
    let image_at = 24 + 4 * header.len();
    let total = image_at + image;
    let mut bytes = words(&[0x10de, 1, total as u32, 24, image_at as u32, image as u32]);
    bytes.extend(words(header));
    bytes.resize(total, 0);
    bytes
}

const REGISTER: u32 = 0x40_4154;
/// Where a record's header has its size after unpacking and its flags; bit 0 means "packed".
const DECODED_SIZE: usize = 12;
const FLAGS: usize = 20;

impl Files {
    pub(crate) fn good() -> Self {
        // `struct nvfw_hs_header`: the debug and the production signature, the file offsets of the
        // patch location and of the signature index, the load header; then what they name.
        let mut unload = vec![56, 16, 72, 16, 88, 92, 96, 36];
        unload.extend([0; 8]);
        unload.extend([0x200, 0]);
        unload.extend(LOAD_HEADER);
        Self {
            pack: pack(&records(REGISTER)),
            bootloader: container(&[0xfd, 0, 0, 0x100, 0, 0], 0x100),
            unload: container(&unload, 0x600),
        }
    }

    pub(crate) fn without_unload_image() -> Self {
        Self { unload: Vec::new(), ..Self::good() }
    }

    /// Runs `test` with these files installed, an empty one missing, and with the parameter on.
    pub(crate) fn installed<T>(&self, test: impl FnOnce() -> T) -> T {
        let installed = Restore(|| {
            fixture_gp100_signed_gr_set(false);
            for slot in 0..3 {
                // SAFETY: takes the file out.
                unsafe { fixture_firmware_file_set(slot, ptr::null(), ptr::null(), 0) };
            }
        });
        let names = [
            c"nvidia-rs/580.178.04/gp100.fw",
            ACR_BOOTLOADER,
            ACR_UNLOAD,
        ];
        let files = [&self.pack, &self.bootloader, &self.unload];
        for (slot, (name, file)) in (0..).zip(names.into_iter().zip(files)) {
            let data = if file.is_empty() { ptr::null() } else { file.as_ptr() };
            // SAFETY: name and file outlive `installed`, which takes them out again.
            unsafe { fixture_firmware_file_set(slot, name.as_ptr().cast(), data, file.len()) };
        }
        let held = fixture_firmware_held();
        fixture_gp100_signed_gr_set(true);
        let result = test();
        drop(installed);
        assert_eq!(fixture_firmware_held(), held, "a file was not released");
        result
    }

    /// What [`collect`] makes of the installed files.
    fn collected() -> Result<Firmware, Failed> {
        let pci = ptr::null_mut();
        // SAFETY: the stubs of the loader, the notes and the log take any token.
        unsafe {
            let pack = LoadedPack::request_legacy(pci, ChipId::Gp100);
            collect(pci, pack.as_ref().map_err(|error| error.errno()))
        }
    }

    /// What [`collect`] says about them.
    fn failure(&self) -> Option<(Prepare, i32)> {
        self.installed(|| Self::collected().err())
    }

    /// The same, and `name` has to be in the log line about it.
    fn failure_naming(&self, name: &str) -> Option<(Prepare, i32)> {
        log_lines();
        let failed = self.failure()?;
        report(ptr::null_mut(), failed);
        let lines = log_lines();
        assert!(lines.contains(name), "{failed:?} without {name}: {lines}");
        Some(failed)
    }

    fn with_records(change: impl FnOnce(&mut Vec<(u32, Vec<u8>)>)) -> Self {
        let mut records = records(REGISTER);
        change(&mut records);
        Self { pack: pack(&records), ..Self::good() }
    }

    fn with_record(descriptor: u32, bytes: Vec<u8>) -> Self {
        Self::with_records(|records| {
            let record = records.iter_mut().find(|record| record.0 == descriptor);
            record.unwrap().1 = bytes;
        })
    }

    /// The same files with another word in the header of a record.
    fn with_header(mut self, descriptor: u32, field: usize, value: u32) -> Self {
        let records = records(REGISTER);
        let index = records.iter().position(|record| record.0 == descriptor);
        let at = 48 + 64 * index.unwrap() + field;
        self.pack[at..at + 4].copy_from_slice(&value.to_le_bytes());
        self
    }

    /// The start is refused because of this record.
    fn lacks(&self, descriptor: u32) {
        let failed = self.failure_naming("gp100.fw lacks a usable record");
        assert_eq!(failed, Some((Prepare::AcrRecords, -22)), "{descriptor:#x}");
    }

    fn without_record(descriptor: u32) -> Self {
        Self::with_records(|records| records.retain(|record| record.0 != descriptor))
    }
}

#[test]
fn a_complete_set_of_files_is_accepted() {
    assert_eq!(Files::good().failure(), None);
}

#[test]
fn a_missing_file_is_named() {
    let good = Files::good;
    // The caller has the line about a pack that is missing or no container.
    let files = Files { pack: Vec::new(), ..good() };
    assert_eq!(files.failure(), Some((Prepare::Pack, -2)));
    let files = Files { pack: vec![0; 64], ..good() };
    assert_eq!(files.failure(), Some((Prepare::Pack, -22)));
    let files = Files { bootloader: Vec::new(), ..good() };
    assert_eq!(files.failure_naming("acr/bl.bin"), Some((Prepare::BootloaderFile, -2)));
    let files = Files::without_unload_image();
    assert_eq!(files.failure_naming("acr/ucode_unload.bin"), Some((Prepare::UnloadFile, -2)));
}

#[test]
fn a_file_of_another_version_or_a_damaged_one_is_refused() {
    let good = Files::good;
    let cut = |mut file: Vec<u8>| {
        file.truncate(file.len() - 4);
        file
    };
    let gpccs_image = 0x114_a478;
    let pack_name = "nvidia-rs/580.178.04/gp100.fw";
    for (files, name, failed) in [
        // An older extractor wrote no graphics records.
        (Files::without_record(gpccs_image), pack_name, (Prepare::Pack, -22)),
        (Files::without_record(ACR_RECORDS[0].0), pack_name, (Prepare::AcrRecords, -2)),
        (
            Files::with_record(ACR_RECORDS[0].0, vec![0; 0x2f00]),
            pack_name,
            (Prepare::AcrRecords, -22),
        ),
        // More than one app.
        (
            Files::with_record(ACR_RECORDS[1].0, words(&[0, 0x100, 0x200, 0x400, 2, 0x100, 0x100, 0, 0])),
            "the ACR in gp100.fw",
            (Prepare::LoadFirmware, -22),
        ),
        (
            Files::with_record(wpr_blob::GP100_NETLIST, vec![0; NETLIST_BYTES + 4]),
            pack_name,
            (Prepare::Netlist, -22),
        ),
        // No register list, and one that names a register of the PMU.
        (
            Files::with_record(wpr_blob::GP100_NETLIST, words(&[0, 0])),
            pack_name,
            (Prepare::NonContextList, -22),
        ),
        (
            Files { pack: pack(&records(0x10_a100)), ..good() },
            pack_name,
            (Prepare::NonContextList, -22),
        ),
        (
            Files { bootloader: cut(good().bootloader), ..good() },
            "acr/bl.bin",
            (Prepare::LoadFirmware, -22),
        ),
        (
            Files { unload: cut(good().unload), ..good() },
            "acr/ucode_unload.bin",
            (Prepare::UnloadFirmware, -22),
        ),
    ] {
        assert_eq!(files.failure_naming(name), Some(failed));
    }
}

/// Each record a start uses, the netlist among them, once cut short and once with one flipped bit,
/// both with the checksum of the undamaged one.
#[test]
fn a_damaged_record_is_refused_and_the_log_names_the_file() {
    type Damage = fn(&mut Vec<u8>);
    let damages: [Damage; 2] = [
        |stored| stored.truncate(stored.len() - 1),
        |stored| *stored.last_mut().unwrap() ^= 1,
    ];
    let good = records(REGISTER);
    assert_eq!(good.len(), ACR_RECORDS.len() + wpr_blob::GP100_IMAGE_RECORDS.len());
    for damaged in 0..good.len() {
        for damage in damages {
            let mut records = good.clone();
            damage(&mut records[damaged].1);
            let pack = pack_with(&records, |index, _| sha256(&good[index].1));
            let failed = Files { pack, ..Files::good() }.failure_naming("gp100.fw is damaged");
            assert_eq!(failed, Some((Prepare::Checksum, DAMAGED)), "{:#x}", good[damaged].0);
        }
    }
}

/// The checksums cover neither the header of a record nor whose bytes it holds.
#[test]
fn a_stored_record_the_region_cannot_use_is_refused() {
    for descriptor in stored_records() {
        Files::good().with_header(descriptor, FLAGS, 1).lacks(descriptor);
        Files::with_record(descriptor, vec![0; 28]).lacks(descriptor);
    }
    let [_, _, fecs, ..] = stored_records();
    Files::with_record(fecs, signature(wpr_blob::FALCON_GPCCS)).lacks(fecs);
}

/// The records of the region that are packed, without the netlist: a header that says "packed" over
/// bytes that are not, and a size that no record of the region has.
#[test]
fn a_packed_record_of_the_region_that_does_not_unpack_is_refused() {
    let stored = stored_records();
    let records = wpr_blob::GP100_IMAGE_RECORDS.into_iter().skip(1);
    let packed: Vec<_> = records.filter(|record| !stored.contains(record)).collect();
    assert_eq!(packed.len(), 4);
    for descriptor in packed {
        let packed = || Files::good().with_header(descriptor, FLAGS, 1);
        packed().lacks(descriptor);
        let too_large = REGION_RECORD_BYTES as u32 + 1;
        packed().with_header(descriptor, DECODED_SIZE, too_large).lacks(descriptor);
    }
}

#[test]
fn a_kernel_without_sha256_does_not_start_unchecked_firmware() {
    let _restore = Restore(|| NO_SHA256.store(0, Ordering::Relaxed));
    NO_SHA256.store(-95, Ordering::Relaxed);
    let failed = Files::good().failure_naming("gp100.fw was not checked");
    assert_eq!(failed, Some((Prepare::Checksum, -95)));
}

#[test]
fn only_the_board_that_ran_it_starts_with_it() {
    let boards = [0x15f7, 0x15f8, 0x15f9].map(|device| board_tested(ptr::null_mut(), device));
    assert_eq!(boards, [false, true, false]);
}
