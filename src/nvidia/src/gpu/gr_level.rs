//! Functions of other objects that the GV100 Graphics InitLocked, StateLoad
//! and StateUnload call (`gr_init`, `gr_load_sequence`, `gr_unload`), as far
//! as a GV100 first open reaches them:
//!
//! - the FIFO engine status query `_nv027871rm` of the idle wait;
//! - the OBJFUSE functions at +100 (`_nv029045rm`) and +118 (`_nv029006rm`)
//!   for the GPC mask (id 0xff000034) and the per-GPC TPC words;
//! - the Falcon functions of the FECS and GPCCS objects: `_nv027641rm` and
//!   GPCCS+80 `_nv029884rm` at load, `_nv027643rm` and GPCCS+88
//!   `_nv029887rm` at unload;
//! - the LPWR query `_nv042917rm` and the mask it tests;
//! - the VBIOS table of register overrides `_nv000194rm`, with the BIT token
//!   that locates it (`_nv037435rm`, token 'P' version 2).
//!
//! Compared with the original instructions by
//! `tools/check_gpu_graphics_level_binary.py`. What a function does not
//! reproduce is refused, never approximated.
use super::registers::RegisterIo;
use crate::mmu::engine_discovery::{translate, Column, EngineRecord, Selector};
use nv_rs_abi::NvStatus;

pub const PBDMA_STATUS: u32 = 0x3080;
pub const ENGINE_STATUS: u32 = 0x2640;
pub const INVALID_ARGUMENT: NvStatus = NvStatus(0x1f);
pub const GENERIC: NvStatus = NvStatus(0xffff);
pub const OUT_OF_IMAGE: NvStatus = NvStatus(0x37);

/// `_nv027871rm(gpu, OBJFIFO, descriptor, 0, &busy, 0)` with a null seventh
/// argument, as the idle wait `_nv033729rm` calls it.
///
/// The PBDMA list of the engine (`_nv040300rm`, column 0) and its runlist
/// (KernelFifo+1b8 `_nv040256rm`, column 3) are looked up first; a failed
/// lookup is the inner error and leaves the caller's answer untouched. Then
/// OBJFIFO+3e8 (`_nv027923rm`) reads the status word of the first PBDMA and,
/// with every output pointer null, does nothing else; OBJFIFO+400
/// (`_nv027859rm`) reads the engine's status word and OBJFIFO+3f8
/// (`_nv028084rm`) stores its bit 15 as the answer.
pub fn engine_busy<S: RegisterIo>(
    io: &mut S,
    records: &[EngineRecord],
    descriptor: u32,
) -> Result<Result<bool, NvStatus>, NvStatus> {
    let selector = Selector::Column(Column::DESCRIPTOR, descriptor);
    let Some(record) = records
        .iter()
        .find(|record| record.descriptor() == descriptor)
    else {
        return Ok(Err(INVALID_ARGUMENT));
    };
    if let Err(status) = translate(records, selector, Column::RUNLIST) {
        return Ok(Err(status));
    }
    io.read32(PBDMA_STATUS.wrapping_add(record.first_pbdma_word().wrapping_mul(4)))?;
    let tag = match translate(records, selector, Column::FIFO_TAG) {
        Ok(found) => found.value,
        Err(status) => return Ok(Err(status)),
    };
    let status = io.read32(ENGINE_STATUS.wrapping_add(tag.wrapping_mul(8)))?;
    Ok(Ok(status >> 15 & 1 != 0))
}

/// Register the Jtag function at +100 (`_nv039060rm`) reads.
pub const JTAG_REGISTER: u32 = 0x13_73a0;
/// What OBJFUSE+168 (`_nv029047rm`) adds to a fuse word offset.
pub const FUSE_BLOCK: u32 = 0x2_1000;
/// Fuse word of id 0xff000034 in `_nv029006rm`: shift 0, mask 0xffffffff.
pub const FUSE_GPC_WORD: u32 = 0xc1c;
pub const FUSE_GPC_MASK_ID: u32 = 0xff00_0034;

/// Diagnostics of the fuse read.
pub trait FuseDiagnostics {
    /// `_nv047869rm(0xe8033c4, 0x8e0000)` and `_nv046745rm(0x8e)`: the Jtag
    /// function answered true.
    fn jtag_asserted(&mut self) -> Result<(), NvStatus>;
}

/// OBJFUSE+100 `_nv029045rm(gpu, fuse, offset, &value, 0)` with GPU+4de4
/// clear: the Jtag function first when Jtag+108 is set (object creation
/// `_nv006537rm` stores 1 for chip HAL 0x23), then register 0x21000 + offset.
/// After OBJFUSE ConstructEngine the word is read through the register
/// aperture `_nv028936rm` built over the same block; that is the same
/// register (`lsfm_mask::fuse_predicate`).
///
/// With GPU+4de4 set the original answers zero for most words without an
/// access; that is not reproduced: `NOT_SUPPORTED`.
pub fn fuse_read<S: RegisterIo + FuseDiagnostics>(
    io: &mut S,
    gpu_4de4: bool,
    jtag_108: bool,
    offset: u32,
) -> Result<u32, NvStatus> {
    if gpu_4de4 {
        return Err(NvStatus::NOT_SUPPORTED);
    }
    // _nv039060rm: true when bit 3 is clear.
    if jtag_108 && io.read32(JTAG_REGISTER)? >> 3 & 1 == 0 {
        io.jtag_asserted()?;
    }
    io.read32(FUSE_BLOCK + (offset & 0xfff))
}

/// OBJFUSE+118 `_nv029006rm(gpu, fuse, 0xff000034, &value)`: the whole fuse
/// word 0xc1c, status 0.
pub fn fuse_gpc_mask<S: RegisterIo + FuseDiagnostics>(
    io: &mut S,
    gpu_4de4: bool,
    jtag_108: bool,
) -> Result<u32, NvStatus> {
    fuse_read(io, gpu_4de4, jtag_108, FUSE_GPC_WORD)
}

/// Register bases the functions at Falcon+1a0 (`_nv027554rm`) and +1b8
/// (`_nv029814rm`) compute from Graphics+1858 (0x400000 on a GV100).
pub const FECS_BASE: u32 = 0x40_9000;
pub const GPCCS_BASE: u32 = 0x41_a000;

/// `_nv027641rm(gpu, FECS)` and GPCCS+80 `_nv029884rm`: both are
/// `_nv028572rm(gpu, falcon, 0)`. On a GV100 Falcon as its constructor leaves
/// it (Falcon+3a2 set, +3b7 clear, no class of the GPU's class list names the
/// engine) the routine stores the register base and returns this status
/// without a register access. `_nv033664rm` does not test the value.
pub const FALCON_LOAD_STATUS: NvStatus = GENERIC;

/// The delay of the Falcon unload.
pub trait FalconIo: RegisterIo {
    /// `os_delay_us(microseconds)`.
    fn delay_us(&mut self, microseconds: u32) -> Result<(), NvStatus>;
}

/// `_nv027643rm(gpu, FECS, flags)` and GPCCS+88 `_nv029887rm`: Falcon+90
/// `_nv028773rm` -> `_nv028772rm` -> `_nv028467rm(gpu, falcon, 0)` on a GV100
/// Falcon that the load function prepared and nothing started: bits 0 and 1
/// of the interface word at base+48 are cleared (`_nv028539rm`; written only
/// when that changes it), then after 1 us base+14 = 0xffffffff
/// (`_nv028746rm`). `flags` selects nothing in this state. Returns 0.
pub fn falcon_unload<S: FalconIo>(io: &mut S, base: u32) -> Result<NvStatus, NvStatus> {
    let word = io.read32(base + 0x48)?;
    if word & 3 != 0 {
        io.write32(base + 0x48, word & !3)?;
    }
    io.delay_us(1)?;
    io.write32(base + 0x14, 0xffff_ffff)?;
    Ok(NvStatus::OK)
}

/// What `_nv021616rm` (the Lpwr constructor's control object, Lpwr+11c0)
/// stores at +e0 before any bit is cleared.
pub const PG_CONTROLS_ALL: u32 = 0x1f_fff7;
/// What `_nv042845rm` stores at +130 for control 0.
pub const PG_CONTROL_0_FEATURES: u32 = 0x53fc_9fbe;

/// Dword +e0 of the Lpwr+11c0 object at the end of `_nv021616rm` when the
/// GPU+2120 (Pmu) object is absent or its byte +5de is clear: every control
/// is removed (`_nv042920rm`). No later routine sets a bit of the dword.
///
/// On a GV100 the byte is always clear: its only writers are bodies of the
/// Pmu functions at +330 and +340 for other chips; GV100 binds `_nv052503rm`
/// and `_nv052489rm`, which do not store it. With the byte set the mask
/// depends on further Pmu and Lpwr bytes and on the registry; that is not
/// reproduced (`None`).
pub const fn pg_controls(pmu_present: bool, pmu_5de: bool) -> Option<u32> {
    if pmu_present && pmu_5de {
        None
    } else {
        Some(0)
    }
}

/// `_nv042917rm(gpu, Lpwr+11c0 object, index, feature)`: `controls` is the
/// dword at +e0 and `features` the dword at +130 + 0x108 * index.
pub const fn lpwr_feature_supported(
    controls: u32,
    features: u32,
    index: u32,
    feature: u32,
) -> bool {
    index < 0x15 && controls >> index & 1 != 0 && features & feature != 0
}

/// Byte +2c8 of the GPU+22e8 object (Pmgr) as the GV100 property initializer
/// `_nv005851rm` stores it.
pub const GV100_PMGR_2C8: bool = true;

/// Whether `_nv051499rm(gpu, GPU+22e8 object)`, which `_nv033298rm` calls
/// when the object exists, does anything: only with the object's byte +21c0
/// set and +2c8 clear does it run the VBIOS script +21d0 names
/// (`_nv000303rm`); otherwise it returns 0 at once.
pub const fn pmgr_051499_acts(byte_21c0: bool, byte_2c8: bool) -> bool {
    byte_21c0 && !byte_2c8
}

/// The OBJVBIOS fields `_nv000194rm` reads through `_nv059988rm`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VbiosPointers {
    /// OBJVBIOS+438: the table offset from the BIT token.
    pub table_438: u32,
    /// OBJVBIOS+124c (`_nv059989rm`): offset of the last-seen image of code
    /// type 0xe0 less the length of the legacy image.
    pub expansion_124c: u32,
    /// OBJVBIOS+1250: length of the first image of code type 0.
    pub base_1250: u32,
}

/// Header words and counted entries of the table, as `_nv000194rm` returns them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverrideTable {
    /// Table byte 0.
    pub version: u32,
    /// Entries stored for the caller: those whose id byte is not zero, or 1
    /// for a table older than version 0x20.
    pub count: u32,
}

/// OBJVBIOS+124c and +1250 from the image list at OBJVBIOS+fd0, as the end
/// of the image acquisition `_nv059933rm` stores them. Each item is an
/// image's offset, length and code type in list order.
///
/// +124c is `_nv059989rm`: the offset of an image of code type 0xe0 less the
/// length of an image of code type 0, each the last one seen when the walk
/// first holds both; zero without such a pair. +1250 is the length of the
/// first image of code type 0, or zero (read from the pseudocode of
/// `_nv059933rm`; the oracle covers `_nv059989rm`).
pub fn vbios_expansion(images: impl Iterator<Item = (u32, u32, u8)>) -> (u32, u32) {
    let (mut extended, mut legacy) = (None, None);
    let (mut expansion, mut base) = (None, None);
    for (offset, length, code_type) in images {
        if code_type == 0xe0 {
            extended = Some(offset);
        } else if code_type == 0 {
            legacy = Some(length);
            base.get_or_insert(length);
        }
        if let (None, Some(extended), Some(legacy)) = (expansion, extended, legacy) {
            expansion = Some(extended.wrapping_sub(legacy));
        }
    }
    (expansion.unwrap_or(0), base.unwrap_or(0))
}

fn bytes<const N: usize>(image: &[u8], offset: u32) -> Option<[u8; N]> {
    let start = offset as usize;
    image.get(start..start.checked_add(N)?)?.try_into().ok()
}

/// Dword counts of the formats `_nv037435rm` reads a version 2 'P' token
/// with ("81d" to "25d" at `.rodata`+0x4c4a63a): the first one the token's
/// size covers is used.
const PERF_FORMATS: [u32; 29] = [
    81, 78, 72, 71, 67, 66, 65, 64, 63, 59, 58, 57, 56, 55, 54, 53, 52, 49, 48, 47, 46, 44, 40, 39,
    38, 37, 29, 26, 25,
];

/// BIT token 'P' (0x50) data version 2 in `_nv037435rm(gpu, vbios, bit)`:
/// the word that becomes OBJVBIOS+438.
///
/// The header is read with format "1w1d1w4b" (header size, token size and
/// token count are bytes 8, 9 and 10) and each token with "2b2w" for token
/// sizes 6 and 7 (id, data version, data size, data pointer). The token data
/// are dwords; OBJVBIOS+438 is dword 24. A later 'P' token overwrites an
/// earlier one; without one the word keeps the zero of object creation.
///
/// `None`: something this function does not reproduce (a read outside the
/// image, a token size below 6 or above 7, a 'P' token of another version or
/// with fewer than 100 bytes, whose formats end before dword 24 or mix field
/// widths).
pub fn bit_perf_table_438(image: &[u8], bit: u32) -> Option<u32> {
    let header: [u8; 12] = bytes(image, bit)?;
    let (header_size, token_size, tokens) = (
        u32::from(header[8]),
        u32::from(header[9]),
        u32::from(header[10]),
    );
    if !(6..8).contains(&token_size) {
        return None;
    }
    let mut pointer = 0u32;
    for index in 0..tokens {
        let token: [u8; 6] = bytes(image, bit + header_size + token_size * index)?;
        if token[0] != 0x50 {
            continue;
        }
        let size = u32::from(crate::le::idx::u16(&token, 2));
        let data = u32::from(crate::le::idx::u16(&token, 4));
        if token[1] != 2 {
            return None;
        }
        let dwords = *PERF_FORMATS.iter().find(|&&count| size >= 4 * count)?;
        // The format is read only when the whole of it is inside the image.
        if (data as usize)
            .checked_add(4 * dwords as usize)
            .is_none_or(|end| end > image.len())
        {
            return None;
        }
        let raw: [u8; 4] = bytes(image, data + 0x60)?;
        pointer = crate::le::idx::u32(&raw, 0);
    }
    Some(pointer)
}

/// `_nv000194rm(gpu, &table)`: the VBIOS table of Graphics register
/// overrides that Graphics+10c0 (`_nv033629rm`) applies during StateLoad.
/// `image` is the VBIOS image OBJVBIOS+2e8 with its length +2f0.
///
/// The offset is OBJVBIOS+438, moved by +124c when it is above +1250
/// (`_nv059988rm`); zero means no table and status 0xffff. A table whose
/// first byte is 0x20 or more has the header "4b" (version, header size,
/// entry size, entries) and entries "1b2d" (id, two values), of which those
/// with a non-zero id are returned. An older table has the same header and
/// one record "5d5d" at the offset its second byte gives.
///
/// A formatted read that does not fit the image returns status 0x37 in the
/// original; so does this. `Err`: more than 0x20 entries, for which the
/// original writes past its caller's buffer.
pub fn vbios_overrides(
    image: &[u8],
    pointers: VbiosPointers,
) -> Result<Result<OverrideTable, NvStatus>, &'static str> {
    let mut offset = pointers.table_438;
    if pointers.base_1250 < offset {
        offset = offset.wrapping_add(pointers.expansion_124c);
    }
    if offset == 0 {
        return Ok(Err(GENERIC));
    }
    // _nv060166rm: a failed read leaves zero.
    let version = bytes::<1>(image, offset).map_or(0, |byte| byte[0]);
    let Some(header) = bytes::<4>(image, offset) else {
        return Ok(Err(OUT_OF_IMAGE));
    };
    if version < 0x20 {
        if bytes::<40>(image, offset.wrapping_add(u32::from(header[1]))).is_none() {
            return Ok(Err(OUT_OF_IMAGE));
        }
        return Ok(Ok(OverrideTable {
            version: u32::from(header[0]),
            count: 1,
        }));
    }
    let (header_size, entry_size, entries) = (
        u32::from(header[1]),
        u32::from(header[2]),
        u32::from(header[3]),
    );
    if entries > 0x20 {
        return Err("VBIOS override table with more than 0x20 entries");
    }
    let mut count = 0;
    for index in 0..entries {
        let Some(entry) = bytes::<9>(image, offset + header_size + entry_size * index) else {
            return Ok(Err(OUT_OF_IMAGE));
        };
        if entry[0] != 0 {
            count += 1;
        }
    }
    Ok(Ok(OverrideTable {
        version: u32::from(header[0]),
        count,
    }))
}

#[cfg(test)]
#[path = "gr_level_tests.rs"]
mod tests;
