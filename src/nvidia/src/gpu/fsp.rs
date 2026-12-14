//! FSP chain-of-trust boot of the GSP-FMC on GB20x (GB202..GB207).
//!
//! On these chips the CPU cannot start the GSP's RISC-V core itself: `kfspGspFmcIsEnforced` is always
//! true on silicon, so the GSP-FMC image, its SHA-384 hash, public key and signature go to the FSP in one
//! `NVDM_TYPE_COT` message, and the FSP authenticates and starts it (`kgspBootstrap_GH100`,
//! `kfspSendBootCommands_GH100`). The FMC then builds WPR2 and starts GSP-RM from the
//! `GSP_FMC_BOOT_PARAMS` it was given.
//!
//! Register offsets and message layouts are the published ones of open-gpu-kernel-modules 580.178.04
//! (MIT): `dev_fsp_pri.h`, `dev_therm_addendum.h`, `fsp_mctp_format.h`, `fsp_nvdm_format.h`,
//! `kern_fsp_cot_payload.h` and `gspifpub.h`.

use super::ga10x_gsp::{copy, rd32, span, span_mut, wr32, wr64, zero, Error, Result};
use super::gsp_boot::riscv_reg::NV_PGSP_FALCON_HWCFG2;
use super::gsp_boot::GspFirmwareChipFamily;
use super::gsp_rpc::mctp_create_nvdm_header;
use super::registers::RegisterIo;
use nv_rs_abi::NvStatus;

/// `NV_THERM_I2CS_SCRATCH_FSP_BOOT_COMPLETE` (`dev_therm_addendum.h`, GB202).
const THERM_FSP_BOOT_COMPLETE: u32 = 0x00ad_00bc;
const FSP_BOOT_SUCCESS: u32 = 0xff;
/// Channel 0 belongs to RM: `NV_PFSP_EMEMC/EMEMD/QUEUE_HEAD/QUEUE_TAIL/MSGQ_HEAD/MSGQ_TAIL(0)`.
const EMEMC: u32 = 0x008f_2ac0;
const EMEMD: u32 = 0x008f_2ac4;
const QUEUE_HEAD: u32 = 0x008f_2c00;
const QUEUE_TAIL: u32 = 0x008f_2c04;
const MSGQ_HEAD: u32 = 0x008f_2c80;
const MSGQ_TAIL: u32 = 0x008f_2c84;
const EMEMC_AINCW: u32 = 1 << 24;
const EMEMC_AINCR: u32 = 1 << 25;
/// `NV_PFSP_FALCON_COMMON_SCRATCH_GROUP_2(0..3)`: the FSP's own error state.
pub const SCRATCH_GROUP_2: u32 = 0x008f_0320;
/// `NV_PFB_FBHUB0_PCIE_FLUSH_SYSMEM_ADDR_LO/HI` (GB10B, GB20x): the address itself, not shifted.
const FBHUB0_FLUSH_SYSMEM_LO: u32 = 0x008a_1d58;
const FBHUB0_FLUSH_SYSMEM_HI: u32 = 0x008a_1d5c;

/// `FSP_EMEM_CHANNEL_RM_SIZE`.
const CHANNEL_BYTES: usize = 1024;
/// MCTP header: SOM | EOM, SEID 0, sequence 0 (one packet).
const MCTP_SINGLE_PACKET: u32 = 0xc000_0000;
const NVDM_TYPE_COT: u8 = 0x14;
const NVDM_TYPE_FSP_RESPONSE: u8 = 0x15;

/// `sizeof(NVDM_PAYLOAD_COT)` (packed).
const COT_BYTES: usize = 860;
/// The chain-of-trust packet: MCTP header, NVDM header, `NVDM_PAYLOAD_COT`.
pub const COT_PACKET_BYTES: usize = 8 + COT_BYTES;
/// `cotPayloadVersion` on every Blackwell chip.
const COT_VERSION: u32 = 2;
const HASH_BYTES: usize = 48;
const PUBLIC_KEY_BYTES: usize = 97;
const SIGNATURE_BYTES: usize = 96;

/// `sizeof(GSP_FMC_BOOT_PARAMS)` on R580 (`580.178.04`).
pub const FMC_ARGS_BYTES: usize = 88;
/// `sizeof(GSP_FMC_BOOT_PARAMS)` on R620+ (`ogkm-620.85.02` `gspifpub.h:140-163`,
/// `kernel_gsp_gh100.c:493` `ct_assert(sizeof(GSP_FMC_BOOT_PARAMS) == 256)`).
pub const FMC_ARGS_R620_BYTES: usize = 256;
/// `GSP_FMC_BOOT_PARAMS_MAGIC_VALUE` (`' ' << 24 | 'C' << 16 | 'M' << 8 | 'F'`).
pub const FMC_BOOT_PARAMS_MAGIC: u32 = 0x2043_4d46;
/// `GSP_DMA_TARGET_COHERENT_SYSTEM`.
const DMA_TARGET_COHERENT_SYSTEM: u32 = 1;

/// `kgspGetFrtsSize_TU102`: 1 MiB, also on GB20x.
pub const FRTS_BYTES: u32 = 0x10_0000;
/// `memmgrGetFBEndReserveSizeEstimate_GB100`.
const FB_END_RESERVE: u64 = 0x22_0000;

/// Chips whose GSP-FMC is started by the FSP through this module: GB20x only. GH100 and GB10x use the same mailbox, with
/// another boot-complete register, other key sizes (GH100) and another sysmem flush register. Neither has been tested.
pub const fn boots_through_fsp(family: GspFirmwareChipFamily) -> bool {
    matches!(family, GspFirmwareChipFamily::Gb20x)
}

/// Distance from the end of FB to the FRTS region, below `kfspPrepareBootCommands_GH100`'s reserve (R580).
pub const fn frts_offset_from_fb_end(pmu_reserved: u64) -> u64 {
    let off = FB_END_RESERVE + pmu_reserved;
    if pmu_reserved == 0 {
        off
    } else {
        (off + 0x1f_ffff) & !0x1f_ffff
    }
}

/// R620 (`620.85.02`) `kfspPrepareBootCommands_GH100` on discrete Blackwell (`GB202..GB207`, where
/// `kfspGetExtraReservedMemorySize = 0`): `NV_ALIGN_UP(VGA_WORKSPACE_SIZE (128 KiB) + pmu_reserved, 128 KiB)`.
pub const fn frts_offset_from_fb_end_r620(pmu_reserved: u64) -> u64 {
    let off = 0x2_0000 + pmu_reserved;
    (off + 0x1_ffff) & !0x1_ffff
}

/// The parts of a linux-firmware `fmc-*.bin`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fmc<'a> {
    pub image: &'a [u8],
    pub hash: &'a [u8],
    pub public_key: &'a [u8],
    pub signature: &'a [u8],
}

/// Byte loop: slice equality lowers to a `bcmp` call.
fn name_is(strings: &[u8], off: usize, want: &[u8]) -> bool {
    let Ok(got) = span(strings, off, want.len() + 1) else {
        return false;
    };
    got[want.len()] == 0 && want.iter().zip(got).all(|(a, b)| a == b)
}

/// Parses the ELF32 container: sections `image`, `hash`, `publickey` and `signature`.
pub fn parse_fmc(elf: &[u8]) -> Result<Fmc<'_>> {
    // ELFCLASS32, little-endian
    if rd32(elf, 0)? != 0x464c_457f || rd32(elf, 4)? & 0xffff != 0x0101 {
        return Err(Error::Unsupported);
    }
    let shoff = rd32(elf, 32)? as usize;
    let shentsize = (rd32(elf, 44)? >> 16) as usize;
    let shnum = (rd32(elf, 48)? & 0xffff) as usize;
    let shstrndx = (rd32(elf, 48)? >> 16) as usize;
    if shentsize < 40 || shstrndx >= shnum {
        return Err(Error::BadLayout);
    }
    let header = |i: usize| -> Result<&[u8]> {
        span(
            elf,
            shoff.checked_add(i * shentsize).ok_or(Error::Truncated)?,
            40,
        )
    };
    let body =
        |h: &[u8]| -> Result<&[u8]> { span(elf, rd32(h, 16)? as usize, rd32(h, 20)? as usize) };
    let strings = body(header(shstrndx)?)?;
    let find = |want: &[u8]| -> Result<&[u8]> {
        for i in 1..shnum {
            let h = header(i)?;
            if name_is(strings, rd32(h, 0)? as usize, want) {
                return body(h);
            }
        }
        Err(Error::BadLayout)
    };
    let fmc = Fmc {
        image: find(b"image")?,
        hash: find(b"hash")?,
        public_key: find(b"publickey")?,
        signature: find(b"signature")?,
    };
    if fmc.image.is_empty()
        || fmc.hash.len() != HASH_BYTES
        || fmc.public_key.len() != PUBLIC_KEY_BYTES
        || fmc.signature.len() != SIGNATURE_BYTES
    {
        return Err(Error::BadLayout);
    }
    Ok(fmc)
}

/// Writes the single-packet chain-of-trust message. FRTS goes to video memory only: the copy in system
/// memory is disabled for a GSP client (`PDB_PROP_KFSP_DISABLE_FRTS_SYSMEM`).
pub fn write_cot_packet(
    out: &mut [u8],
    fmc: &Fmc<'_>,
    fmc_dma: u64,
    args_dma: u64,
    frts_from_fb_end: u64,
) -> Result<()> {
    let out = span_mut(out, 0, COT_PACKET_BYTES)?;
    zero(out);
    wr32(out, 0, MCTP_SINGLE_PACKET)?;
    wr32(out, 4, mctp_create_nvdm_header(NVDM_TYPE_COT))?;
    let p = span_mut(out, 8, COT_BYTES)?;
    wr32(p, 0, COT_VERSION | (COT_BYTES as u32) << 16)?;
    wr64(p, 4, fmc_dma)?;
    // +12 frtsSysmemOffset, +20 frtsSysmemSize: zero
    wr64(p, 24, frts_from_fb_end)?;
    wr32(p, 32, FRTS_BYTES)?;
    copy(span_mut(p, 36, HASH_BYTES)?, fmc.hash);
    copy(span_mut(p, 84, PUBLIC_KEY_BYTES)?, fmc.public_key);
    copy(span_mut(p, 468, SIGNATURE_BYTES)?, fmc.signature);
    wr64(p, 852, args_dma)
}

/// Writes `GSP_FMC_BOOT_PARAMS` (R580 88-byte layout): where the FMC finds `GspFwWprMeta` and where GSP-RM finds its LibOS arguments.
pub fn write_fmc_args(out: &mut [u8], wpr_meta_dma: u64, libos_dma: u64) -> Result<()> {
    let out = span_mut(out, 0, FMC_ARGS_BYTES)?;
    zero(out);
    // bootGspRmParams
    wr32(out, 8, DMA_TARGET_COHERENT_SYSTEM)?;
    wr32(out, 12, 256)?; // sizeof(GspFwWprMeta)
    wr64(out, 16, wpr_meta_dma)?;
    wr32(out, 36, 1)?; // bIsGspRmBoot
                       // gspRmParams
    wr32(out, 40, DMA_TARGET_COHERENT_SYSTEM)?;
    wr64(out, 48, libos_dma)
}

/// Writes `GSP_FMC_BOOT_PARAMS` (R620 256-byte `NV_ABI_STABLE` layout verified by gcc `offsetof`
/// against `ogkm-620.85.02` `gspifpub.h:140-163` and `kernel_gsp_gh100.c:493-555`).
///
/// On discrete Blackwell (`GB202..GB207`), `bIcuEnabled`, `bScrubCbcSr`, `flags`,
/// `WAR_5107790_SYSMEM_FLUSH_ADDR`, and `bTdispEnabled` are all `false`/`0`.
pub fn write_fmc_args_r620(out: &mut [u8], wpr_meta_dma: u64, libos_dma: u64) -> Result<()> {
    let out = span_mut(out, 0, FMC_ARGS_R620_BYTES)?;
    zero(out);
    wr32(out, 0, FMC_BOOT_PARAMS_MAGIC)?;
    // u16 size = 256, u16 reserved0 = 0
    wr32(out, 4, FMC_ARGS_R620_BYTES as u32)?;
    // bootGspRmParams (+64)
    wr32(out, 64, DMA_TARGET_COHERENT_SYSTEM)?;
    wr32(out, 68, 256)?; // sizeof(GspFwWprMeta)
    wr64(out, 72, wpr_meta_dma)?;
    // bIsGspRmBoot = 1; bInstInSysMode = bIcuEnabled = bScrubCbcSr = 0
    wr32(out, 92, 1)?;
    // gspRmParams (+128)
    wr32(out, 128, DMA_TARGET_COHERENT_SYSTEM)?;
    wr64(out, 136, libos_dma)
}

/// `kmemsysProgramSysmemFlushBuffer_GB10B`.
pub fn program_sysmem_flush(
    io: &mut impl RegisterIo,
    dma: u64,
) -> core::result::Result<(), NvStatus> {
    io.write32(FBHUB0_FLUSH_SYSMEM_HI, (dma >> 32) as u32 & 0x000f_ffff)?;
    io.write32(FBHUB0_FLUSH_SYSMEM_LO, dma as u32)
}

/// `_kfspWaitBootCond_GB202`: the FSP finished its own secure boot.
pub fn boot_complete(io: &mut impl RegisterIo) -> core::result::Result<bool, NvStatus> {
    Ok(io.read32(THERM_FSP_BOOT_COMPLETE)? == FSP_BOOT_SUCCESS)
}

/// `kfspCanSendPacket_GH100`: both queues are empty (and the GPU still answers).
pub fn can_send(io: &mut impl RegisterIo) -> core::result::Result<bool, NvStatus> {
    let head = io.read32(QUEUE_HEAD)?;
    Ok(head != u32::MAX
        && head == io.read32(QUEUE_TAIL)?
        && io.read32(MSGQ_HEAD)? == io.read32(MSGQ_TAIL)?)
}

/// `kfspSendPacket_GH100`: writes one packet into the FSP's EMEM and rings the queue.
pub fn send(io: &mut impl RegisterIo, packet: &[u8]) -> core::result::Result<(), NvStatus> {
    if packet.is_empty() || packet.len() > CHANNEL_BYTES || !packet.len().is_multiple_of(4) {
        return Err(NvStatus(0x1f)); // NV_ERR_INVALID_ARGUMENT
    }
    io.write32(EMEMC, EMEMC_AINCW)?;
    for w in packet.as_chunks::<4>().0 {
        io.write32(EMEMD, u32::from_le_bytes(*w))?;
    }
    // TAIL is the last word written; HEAD goes last because it interrupts the FSP
    io.write32(QUEUE_TAIL, packet.len() as u32 - 4)?;
    io.write32(QUEUE_HEAD, 0)
}

/// `NVDM_PAYLOAD_COMMAND_RESPONSE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reply {
    pub task_id: u32,
    pub command: u32,
    /// `FSP_OK` is 0.
    pub error: u32,
}

/// Takes the FSP's reply out of the message queue; `None` while there is none.
pub fn take_reply(io: &mut impl RegisterIo) -> core::result::Result<Option<Reply>, NvStatus> {
    let head = io.read32(MSGQ_HEAD)?;
    let tail = io.read32(MSGQ_TAIL)?;
    if head == tail {
        return Ok(None);
    }
    let bytes = tail.wrapping_sub(head).wrapping_add(4) as usize;
    let mut w = [0u32; 5];
    if (20..=CHANNEL_BYTES).contains(&bytes) {
        io.write32(EMEMC, EMEMC_AINCR)?;
        for v in w.iter_mut() {
            *v = io.read32(EMEMD)?;
        }
    }
    // TAIL = HEAD: the packet was received
    io.write32(MSGQ_TAIL, head)?;
    io.write32(MSGQ_HEAD, head)?;
    if w[1] != mctp_create_nvdm_header(NVDM_TYPE_FSP_RESPONSE) {
        return Err(NvStatus(0x25)); // NV_ERR_INVALID_DATA
    }
    Ok(Some(Reply {
        task_id: w[2],
        command: w[3],
        error: w[4],
    }))
}

/// `_kfspIsGspTargetMaskReleased`: the GSP's registers answer the CPU again (`0xbadf41xx` or 0 while they are
/// the FSP's alone).
pub fn gsp_released(io: &mut impl RegisterIo) -> core::result::Result<bool, NvStatus> {
    let v = io.read32(NV_PGSP_FALCON_HWCFG2)?;
    Ok(v != 0 && v & 0xffff_ff00 != 0xbadf_4100)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::gpu::ga10x_gsp::rd64;
    use std::collections::BTreeMap;
    use std::vec;
    use std::vec::Vec;

    fn fmc_elf(parts: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let mut names = vec![0u8];
        names.extend_from_slice(b".shstrtab\0");
        let shnum = parts.len() + 2;
        let mut elf = vec![0u8; 52 + 40 * shnum];
        elf[..7].copy_from_slice(&[0x7f, b'E', b'L', b'F', 1, 1, 1]);
        wr32(&mut elf, 32, 52).unwrap();
        wr32(&mut elf, 44, 40 << 16).unwrap();
        wr32(&mut elf, 48, shnum as u32 | 1 << 16).unwrap();
        for (i, (name, data)) in parts.iter().enumerate() {
            let h = 52 + 40 * (i + 2);
            let (name_off, off) = (names.len() as u32, elf.len() as u32);
            names.extend_from_slice(name.as_bytes());
            names.push(0);
            elf.extend_from_slice(data);
            wr32(&mut elf, h, name_off).unwrap();
            wr32(&mut elf, h + 16, off).unwrap();
            wr32(&mut elf, h + 20, data.len() as u32).unwrap();
        }
        let off = elf.len() as u32;
        elf.extend_from_slice(&names);
        wr32(&mut elf, 52 + 40 + 16, off).unwrap();
        wr32(&mut elf, 52 + 40 + 20, names.len() as u32).unwrap();
        elf
    }

    fn sample() -> Vec<u8> {
        fmc_elf(&[
            ("hash", vec![0x11; 48]),
            ("signature", vec![0x22; 96]),
            ("publickey", vec![0x33; 97]),
            ("image", vec![0x44; 4096]),
        ])
    }

    #[test]
    fn fmc_container_is_parsed_and_checked() {
        let elf = sample();
        let f = parse_fmc(&elf).unwrap();
        assert_eq!((f.image.len(), f.image[0]), (4096, 0x44));
        assert_eq!(
            (f.hash[0], f.public_key[0], f.signature[0]),
            (0x11, 0x33, 0x22)
        );
        assert_eq!(parse_fmc(&elf[..60]), Err(Error::Truncated));
        assert_eq!(parse_fmc(&[0u8; 64]), Err(Error::Unsupported));
        // a GH100 container (384-byte key) is not one of these chips'
        let gh100 = fmc_elf(&[
            ("hash", vec![0; 48]),
            ("signature", vec![0; 384]),
            ("publickey", vec![0; 384]),
            ("image", vec![0; 16]),
        ]);
        assert_eq!(parse_fmc(&gh100), Err(Error::BadLayout));
        // a name that is only a prefix does not match
        let prefix = fmc_elf(&[
            ("hash2", vec![0; 48]),
            ("signature", vec![0; 96]),
            ("publickey", vec![0; 97]),
            ("image", vec![0; 16]),
        ]);
        assert_eq!(parse_fmc(&prefix), Err(Error::BadLayout));
    }

    #[test]
    fn cot_packet_matches_nvdm_payload_cot() {
        let elf = sample();
        let f = parse_fmc(&elf).unwrap();
        let mut p = [0xffu8; COT_PACKET_BYTES];
        write_cot_packet(&mut p, &f, 0x1_2345_6000, 0x1_2345_7000, 0x1c0_0000).unwrap();
        assert_eq!(rd32(&p, 0).unwrap(), 0xc000_0000);
        assert_eq!(rd32(&p, 4).unwrap(), 0x1410_de7e);
        assert_eq!(rd32(&p, 8).unwrap(), 860 << 16 | 2);
        assert_eq!(rd64(&p, 8 + 4).unwrap(), 0x1_2345_6000);
        assert_eq!(rd64(&p, 8 + 12).unwrap(), 0);
        assert_eq!(rd32(&p, 8 + 20).unwrap(), 0);
        assert_eq!(rd64(&p, 8 + 24).unwrap(), 0x1c0_0000);
        assert_eq!(rd32(&p, 8 + 32).unwrap(), 0x10_0000);
        assert!(p[8 + 36..8 + 84].iter().all(|&b| b == 0x11));
        assert!(p[8 + 84..8 + 84 + 97].iter().all(|&b| b == 0x33));
        assert!(p[8 + 84 + 97..8 + 468].iter().all(|&b| b == 0));
        assert!(p[8 + 468..8 + 468 + 96].iter().all(|&b| b == 0x22));
        assert!(p[8 + 468 + 96..8 + 852].iter().all(|&b| b == 0));
        assert_eq!(rd64(&p, 8 + 852).unwrap(), 0x1_2345_7000);
    }

    #[test]
    fn fmc_args_match_gsp_fmc_boot_params() {
        let mut a = [0xffu8; FMC_ARGS_BYTES];
        write_fmc_args(&mut a, 0x1111_1000, 0x2222_2000).unwrap();
        assert_eq!(rd32(&a, 0).unwrap(), 0);
        assert_eq!((rd32(&a, 8).unwrap(), rd32(&a, 12).unwrap()), (1, 256));
        assert_eq!(rd64(&a, 16).unwrap(), 0x1111_1000);
        assert_eq!(rd64(&a, 24).unwrap(), 0);
        assert_eq!((rd32(&a, 32).unwrap(), rd32(&a, 36).unwrap()), (0, 1));
        assert_eq!(rd32(&a, 40).unwrap(), 1);
        assert_eq!(rd64(&a, 48).unwrap(), 0x2222_2000);
        assert!(a[56..].iter().all(|&b| b == 0));
    }

    #[test]
    fn fmc_args_r620_match_ogkm_620_85_02_gsp_fmc_boot_params() {
        let mut a = [0xffu8; FMC_ARGS_R620_BYTES];
        write_fmc_args_r620(&mut a, 0x1111_1000, 0x2222_2000).unwrap();
        assert_eq!(rd32(&a, 0).unwrap(), 0x2043_4d46);
        assert_eq!(rd32(&a, 4).unwrap(), 256);
        assert!(a[8..64].iter().all(|&b| b == 0));
        assert_eq!((rd32(&a, 64).unwrap(), rd32(&a, 68).unwrap()), (1, 256));
        assert_eq!(rd64(&a, 72).unwrap(), 0x1111_1000);
        assert!(a[80..92].iter().all(|&b| b == 0));
        assert_eq!(rd32(&a, 92).unwrap(), 1);
        assert!(a[96..128].iter().all(|&b| b == 0));
        assert_eq!(rd32(&a, 128).unwrap(), 1);
        assert_eq!(rd32(&a, 132).unwrap(), 0);
        assert_eq!(rd64(&a, 136).unwrap(), 0x2222_2000);
        assert!(a[144..].iter().all(|&b| b == 0));
        // Short buffer rejected cleanly.
        let mut short = [0u8; FMC_ARGS_BYTES];
        assert!(write_fmc_args_r620(&mut short, 0x1000, 0x2000).is_err());
    }

    #[test]
    fn frts_sits_below_the_pmu_reserve() {
        assert_eq!(frts_offset_from_fb_end(0), 0x22_0000);
        assert_eq!(frts_offset_from_fb_end(0x192_0000), 0x1c0_0000);
        assert_eq!(frts_offset_from_fb_end_r620(0), 0x2_0000);
        assert_eq!(frts_offset_from_fb_end_r620(0x90_0000), 0x92_0000);
    }

    /// A register file with the FSP's EMEM behind EMEMC / EMEMD.
    #[derive(Default)]
    struct Mock {
        regs: BTreeMap<u32, u32>,
        emem: Vec<u32>,
        at: usize,
        order: Vec<u32>,
    }

    impl RegisterIo for Mock {
        fn read32(&mut self, offset: u32) -> core::result::Result<u32, NvStatus> {
            if offset == EMEMD {
                assert_eq!(self.regs[&EMEMC], EMEMC_AINCR);
                self.at += 1;
                return Ok(self.emem[self.at - 1]);
            }
            Ok(self.regs.get(&offset).copied().unwrap_or(0))
        }
        fn write32(&mut self, offset: u32, value: u32) -> core::result::Result<(), NvStatus> {
            self.order.push(offset);
            match offset {
                EMEMD => {
                    assert_eq!(self.regs[&EMEMC], EMEMC_AINCW);
                    self.emem.push(value);
                }
                EMEMC => {
                    self.at = 0;
                    self.regs.insert(offset, value);
                }
                _ => {
                    self.regs.insert(offset, value);
                }
            }
            Ok(())
        }
    }

    #[test]
    fn packet_goes_out_tail_first_and_reply_is_acknowledged() {
        let mut io = Mock::default();
        assert_eq!(can_send(&mut io), Ok(true));
        assert_eq!(take_reply(&mut io), Ok(None));
        let packet: Vec<u8> = (0..COT_PACKET_BYTES as u32).map(|b| b as u8).collect();
        send(&mut io, &packet).unwrap();
        assert_eq!(io.emem.len(), COT_PACKET_BYTES / 4);
        assert_eq!(io.emem[0], 0x0302_0100);
        assert_eq!(io.regs[&QUEUE_TAIL], COT_PACKET_BYTES as u32 - 4);
        assert_eq!(io.order[io.order.len() - 2..], [QUEUE_TAIL, QUEUE_HEAD]);
        assert_eq!(can_send(&mut io), Ok(false));
        assert!(send(&mut io, &[0u8; 1028]).is_err());
        assert!(send(&mut io, &[0u8; 6]).is_err());

        // a refusal (0xa1, invalid data) is returned, and TAIL = HEAD empties the queue
        io.emem = vec![0xc000_0000, 0x1510_de7e, 2, 0x14, 0xa1];
        io.regs.insert(MSGQ_TAIL, 16);
        assert_eq!(
            take_reply(&mut io),
            Ok(Some(Reply {
                task_id: 2,
                command: 0x14,
                error: 0xa1
            }))
        );
        assert_eq!(take_reply(&mut io), Ok(None));

        // another message type is not a reply, and is dropped too
        io.emem = vec![0xc000_0000, 0x1810_de7e, 0, 0, 0];
        io.regs.insert(MSGQ_TAIL, 16);
        assert!(take_reply(&mut io).is_err());
        assert_eq!(take_reply(&mut io), Ok(None));
    }

    #[test]
    fn readiness_registers() {
        let mut io = Mock::default();
        assert_eq!(boot_complete(&mut io), Ok(false));
        io.regs.insert(THERM_FSP_BOOT_COMPLETE, 0xff);
        assert_eq!(boot_complete(&mut io), Ok(true));
        for (v, released) in [(0, false), (0xbadf_4124, false), (0x8000_2000, true)] {
            io.regs.insert(NV_PGSP_FALCON_HWCFG2, v);
            assert_eq!(gsp_released(&mut io), Ok(released));
        }
    }
}
