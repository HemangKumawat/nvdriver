//! Owner of the packed firmware container loaded through the Linux firmware
//! loader. The container replaces the read-only data the original driver
//! carries: tools/extract_gv100_firmware.py copies the stored descriptor bytes
//! out of the user's own 580.178.04 driver. Loading proves only that the file
//! is present and well formed; the payloads remain packed and untrusted.
use core::{ffi::c_void, ptr::NonNull};
use nv_rs_core::gpu::firmware_pack::{self, Pack};

/// Path below the firmware search directories, NUL terminated.
const GV100: &[u8] = b"nvidia-rs/580.178.04/gv100.fw\0";
const GM20X: &[u8] = b"nvidia-rs/580.178.04/gm20x.fw\0";
const GP100: &[u8] = b"nvidia-rs/580.178.04/gp100.fw\0";
const GP10X: &[u8] = b"nvidia-rs/580.178.04/gp10x.fw\0";
const GP104_RUNTIME: &[u8] = b"nvidia-rs/580.178.04/gp104-runtime.fw\0";

unsafe extern "C" {
    fn nv_rs_firmware_request(
        pci: *mut c_void,
        name: *const u8,
        data: *mut *const u8,
        size: *mut usize,
        handle: *mut *mut c_void,
    ) -> i32;
    fn nv_rs_firmware_release(handle: *mut c_void);
}

/// A file held by the Linux firmware loader until `nv_rs_firmware_release(handle)`.
pub(crate) struct Requested {
    pub handle: NonNull<c_void>,
    pub data: NonNull<u8>,
    pub size: usize,
}

/// Owner of one [`Requested`] file.
pub(crate) struct FirmwareFile(Requested);

impl FirmwareFile {
    /// # Safety
    /// Same requirements as [`request_cstr`].
    pub(crate) unsafe fn request(pci: *mut c_void, name: *const u8) -> Result<Self, RequestError> {
        // SAFETY: the caller's contract.
        unsafe { request_cstr(pci, name) }.map(Self)
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        // SAFETY: the loader keeps the buffer alive and unchanged until the release in `drop`.
        unsafe { core::slice::from_raw_parts(self.0.data.as_ptr(), self.0.size) }
    }
}

impl Drop for FirmwareFile {
    fn drop(&mut self) {
        // SAFETY: the handle came from `request_cstr`, and this is its only owner.
        unsafe { nv_rs_firmware_release(self.0.handle.as_ptr()) };
    }
}

/// A failed request holds nothing; any returned handle was released.
pub(crate) use nv_rs_core::gpu::gsp_image::FirmwareRequestError as RequestError;

/// `nv_rs_firmware_request` for the NUL-terminated `name`.
/// # Safety
/// `pci` is the live adapter token of the calling owner, `name` points to a NUL-terminated
/// string, and the caller is in sleepable process context without spinlocks held.
#[inline(never)]
pub(crate) unsafe fn request_cstr(
    pci: *mut c_void,
    name: *const u8,
) -> Result<Requested, RequestError> {
    let mut data = core::ptr::null();
    let mut size = 0usize;
    let mut handle = core::ptr::null_mut();
    let error = unsafe { nv_rs_firmware_request(pci, name, &mut data, &mut size, &mut handle) };
    if let (0, Some(handle), Some(data)) =
        (error, NonNull::new(handle), NonNull::new(data.cast_mut()))
    {
        return Ok(Requested { handle, data, size });
    }
    // Whatever the loader handed back on a failure is released, also with an
    // errno (the C loader sets no handle then; the GA10x path always did this).
    if !handle.is_null() {
        unsafe { nv_rs_firmware_release(handle) };
    }
    Err(if error != 0 {
        RequestError::Loader(error)
    } else {
        RequestError::NoData
    })
}

/// [`request_cstr`] for a path given without its NUL (a driver profile's firmware name):
/// empty or 96 bytes and longer is `Loader(-EINVAL)`. The path is terminated in a stack buffer with
/// volatile stores, which keep the copy from becoming a `memcpy` call.
/// # Safety
/// Same requirements as [`request_cstr`].
#[inline(never)]
pub(crate) unsafe fn request_bytes(
    pci: *mut c_void,
    raw: &[u8],
) -> Result<Requested, RequestError> {
    if raw.is_empty() || raw.len() >= 96 {
        return Err(RequestError::Loader(-22));
    }
    let mut buf = core::mem::MaybeUninit::<[u8; 96]>::uninit();
    let dst = buf.as_mut_ptr().cast::<u8>();
    for (i, &b) in raw.iter().enumerate() {
        unsafe { core::ptr::write_volatile(dst.add(i), b) };
    }
    unsafe { core::ptr::write_volatile(dst.add(raw.len()), 0) };
    unsafe { request_cstr(pci, dst.cast_const()) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The Linux firmware loader's errno; -2 when the file is not installed.
    Request(i32),
    Format(firmware_pack::Error),
}

impl Error {
    /// The errno of the request, -22 for a file that is no container.
    pub(crate) fn errno(self) -> i32 {
        match self {
            Self::Request(error) => error,
            Self::Format(_) => -22,
        }
    }
}

pub struct LoadedPack(FirmwareFile);

impl LoadedPack {
    /// Load and validate a named packed firmware container for this PCI function.
    /// # Safety
    /// `pci` is the live adapter token of the calling owner, `path_cstr` is NUL-terminated,
    /// and the caller is in sleepable process context without spinlocks held.
    pub unsafe fn request_named(pci: *mut c_void, path_cstr: &[u8]) -> Result<Self, Error> {
        // SAFETY: the caller's contract, which is the one of `request_cstr`.
        let file = unsafe { FirmwareFile::request(pci, path_cstr.as_ptr()) }
            .map_err(|e| Error::Request(e.errno()))?;
        // Validate once here; `pack` relies on it.
        Pack::parse(file.bytes()).map_err(Error::Format)?;
        Ok(Self(file))
    }

    /// Load and validate the GV100 container for this PCI function.
    /// # Safety
    /// `pci` is the live adapter token of the calling owner and the caller is
    /// in sleepable process context without spinlocks held.
    pub unsafe fn request_gv100(pci: *mut c_void) -> Result<Self, Error> {
        unsafe { Self::request_named(pci, GV100) }
    }

    /// Load and validate the Maxwell/Pascal pre-GSP container for `chip_id`.
    /// # Safety
    /// Same requirements as [`Self::request_gv100`].
    pub unsafe fn request_legacy(
        pci: *mut c_void,
        chip_id: nv_rs_core::gpu::legacy_hal::chip::ChipId,
    ) -> Result<Self, Error> {
        use nv_rs_core::gpu::legacy_hal::chip::ChipId;
        let path = match chip_id {
            // Kepler uses the 470 line; the 580.178.04 extractor ships no Kepler
            // pre-GSP pack. The boot path refuses Kepler before requesting any pack.
            ChipId::Gk104 | ChipId::Gk106 | ChipId::Gk107 => return Err(Error::Request(-95)),
            ChipId::Gm107 | ChipId::Gm108 | ChipId::Gm200 | ChipId::Gm204 | ChipId::Gm206 => GM20X,
            ChipId::Gp100 => GP100,
            ChipId::Gp102 | ChipId::Gp104 | ChipId::Gp106 | ChipId::Gp107 | ChipId::Gp108 => GP10X,
        };
        unsafe { Self::request_named(pci, path) }
    }

    /// Load and validate the GP104/GP106 runtime container (`gp104-runtime.fw`), if installed.
    /// # Safety
    /// Same requirements as [`Self::request_gv100`].
    pub unsafe fn request_gp104_runtime(pci: *mut c_void) -> Result<Self, Error> {
        // SAFETY: caller upholds the sleepable process-context and `pci` pointer contract of `request_named`.
        unsafe { Self::request_named(pci, GP104_RUNTIME) }
    }

    pub fn size(&self) -> usize {
        self.0.bytes().len()
    }

    pub fn pack(&self) -> Result<Pack<'_>, Error> {
        Pack::parse(self.0.bytes()).map_err(Error::Format)
    }
}
