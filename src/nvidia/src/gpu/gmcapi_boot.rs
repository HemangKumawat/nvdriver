//! R620 GSP -> CPU boot requests. Layouts: NVIDIA 620.85.02 rmgspseq.h;
//! execution: kernel_gsp_falcon_{tu102,ga102}.c and kernel_falcon_{tu102,ga102}.c.
//! Only the target Turing / GA10x paths are admitted. No PCI acquisition here.
use super::ga10x_gsp::{rd32, rd64, span, Error, Result};
use super::gsp_gmc::{self, HsBinaryParams, HsFalconIo};
use super::gsp_rpc::{GmcApiHeader, GMCAPI_HEADER_BYTES, GMCAPI_HEADER_COMMAND_ID_MASK};
use super::registers::RegisterIo;
use nv_rs_abi::NvStatus;

pub use super::gsp_rpc::gmcapi_cmd::{
    EXEC_GENERIC_BOOTLOADER, EXEC_HS_BINARY, GSP_RESUME_DONE as RESUME_DONE, MMU_FAULT_QUEUED,
};
pub const GENERIC_BYTES: usize = 112;
pub const HS_BYTES: usize = 80;
pub const DESC_BYTES: usize = 84;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Generic<'a> {
    pub descriptor: &'a [u8],
    pub ctx_dma: u32,
    pub aperture: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub physical: u64,
    pub destination: u32,
    pub offset: u32,
    pub bytes: u32,
    pub command: u32,
}

impl Transfer {
    fn validate(self) -> Result<Self> {
        // Reject truncation in 49-bit physical / 24-bit destination registers,
        // wraparound in the block loop, and partial 256-byte DMA blocks.
        if self.physical >= 1 << 49
            || self.physical & 255 != 0
            || (self.destination | self.offset | self.bytes) & 255 != 0
            || u64::from(self.destination) + u64::from(self.bytes) > 1 << 24
            || u64::from(self.offset) + u64::from(self.bytes) > u64::from(u32::MAX)
            || self
                .physical
                .checked_add(u64::from(self.offset))
                .and_then(|v| v.checked_add(u64::from(self.bytes)))
                .is_none_or(|v| v > 1 << 49)
        {
            return Err(Error::BadLayout);
        }
        Ok(self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hs {
    pub imem: Transfer,
    pub dmem: Transfer,
    pub signature: u32,
    pub engine_mask: u32,
    pub ucode_id: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event<'a> {
    Generic(Generic<'a>),
    Hs(Hs),
    ResumeDone(u64),
    MmuFaultQueued,
}

/// Decode the logical NVDM payload returned by the current GMC transport. The
/// transport owns queue framing; this boundary checks the unmasked header,
/// fire-and-forget union and exact declared extent before exposing an event.
/// Sequence remains a full u64, including the firmware event high bit.
pub fn parse_record(record: &[u8], turing: bool) -> Result<(GmcApiHeader, Event<'_>)> {
    let header = GmcApiHeader::decode(record).map_err(|_| Error::Truncated)?;
    if header.size as usize != record.len() - GMCAPI_HEADER_BYTES {
        return Err(Error::BadLayout);
    }
    Ok((
        header,
        parse_event(header, &record[GMCAPI_HEADER_BYTES..], turing)?,
    ))
}

pub fn parse_event(header: GmcApiHeader, p: &[u8], turing: bool) -> Result<Event<'_>> {
    if header.command & !GMCAPI_HEADER_COMMAND_ID_MASK != 0
        || header.param != 0
        || header.size as usize != p.len()
    {
        return Err(Error::BadLayout);
    }
    match header.command {
        EXEC_GENERIC_BOOTLOADER if turing => {
            span(p, 0, GENERIC_BYTES)?;
            let ctx_dma = rd32(p, 32)?;
            if ctx_dma >= 8 || rd32(p, 84)? != DESC_BYTES as u32 {
                return Err(Error::BadLayout);
            }
            let aperture = match (rd32(p, 88)?, rd32(p, 92)?) {
                (2, _) => 4, // FB, physical; cache attribute irrelevant
                (1, 0) => 5, // coherent system memory
                (1, 1) => 6, // noncoherent system memory
                _ => return Err(Error::Unsupported),
            };
            Ok(Event::Generic(Generic {
                descriptor: &p[..DESC_BYTES],
                ctx_dma,
                aperture,
            }))
        }
        EXEC_HS_BINARY if !turing => {
            span(p, 0, HS_BYTES)?;
            let decoded = HsBinaryParams::decode(p).ok_or(Error::Truncated)?;
            let dmem_va = decoded.ucode_dmem_va;
            Ok(Event::Hs(Hs {
                imem: Transfer {
                    physical: decoded.imem_phys_addr,
                    destination: decoded.ucode_imem_pa,
                    offset: decoded.ucode_imem_va,
                    bytes: decoded.ucode_imem_size,
                    command: 0x614,
                }
                .validate()?,
                dmem: Transfer {
                    physical: decoded.dmem_phys_addr,
                    destination: decoded.ucode_dmem_pa,
                    offset: if dmem_va == u32::MAX { 0 } else { dmem_va },
                    bytes: decoded.ucode_dmem_size,
                    command: if dmem_va == u32::MAX { 0x600 } else { 0x10600 },
                }
                .validate()?,
                signature: decoded.hs_sig_dmem_addr,
                engine_mask: decoded.engine_id_mask,
                ucode_id: decoded.ucode_id,
            }))
        }
        RESUME_DONE => Ok(Event::ResumeDone(rd64(p, 0)?)),
        MMU_FAULT_QUEUED if p.is_empty() => Ok(Event::MmuFaultQueued),
        _ => Err(Error::Unsupported),
    }
}

/// Monotonic time plus bounded waits supplied by the host; tests use fake time.
pub trait BootIo: RegisterIo {
    fn now_us(&self) -> u64;
    fn delay_us(&mut self, us: u32);
    /// Optional diagnostic observation. It cannot change the execution result;
    /// implementors must retain failures as evidence, without device writes.
    fn checkpoint(&mut self, _point: Checkpoint) {}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checkpoint {
    FalconReset,
    FalconHalted,
    ApertureRestored,
    RiscvReset,
    RiscvResumed,
}

const GSP: u32 = 0x110000;
const SEC2: u32 = 0x840000;
const TIMEOUT: NvStatus = NvStatus(0x65);
const IO_ERROR: NvStatus = NvStatus(0x40);
const WAIT_US: u64 = 2_000_000;

struct Executor<'a, T> {
    io: &'a mut T,
    turing: bool,
    libos: u64,
    app_version: u32,
}

impl<T: BootIo> Executor<'_, T> {
    fn read(&mut self, reg: u32) -> core::result::Result<u32, NvStatus> {
        let v = self.io.read32(reg)?;
        if v == u32::MAX || v & 0xffff0000 == 0xbadf0000 {
            Err(IO_ERROR)
        } else {
            Ok(v)
        }
    }
    fn write(&mut self, reg: u32, value: u32) -> core::result::Result<(), NvStatus> {
        self.io.write32(reg, value)
    }
    fn mask(&mut self, reg: u32, mask: u32, value: u32) -> core::result::Result<(), NvStatus> {
        let old = self.read(reg)?;
        self.write(reg, (old & !mask) | value)
    }
    fn poll(
        &mut self,
        reg: u32,
        mask: u32,
        value: u32,
        us: u64,
    ) -> core::result::Result<(), NvStatus> {
        let start = self.io.now_us();
        loop {
            if self.read(reg)? & mask == value {
                return Ok(());
            }
            if self.io.now_us().saturating_sub(start) >= us {
                return Err(TIMEOUT);
            }
            self.io.delay_us(10);
        }
    }
    // This is the complete kflcnReset/ResetIntoRiscv TU/GA boot HAL contract.
    // gsp_boot::reset_gsp_falcon is a teardown-oriented reset: it deliberately
    // omits FALCON_RM, uses a DMACTL scrub for both families and does not select
    // the GA RISC-V core. Reusing it here would change the published boot order.
    fn reset(&mut self, riscv: bool) -> core::result::Result<(), NvStatus> {
        if !self.turing {
            // NVIDIA deliberately tolerates RESET_READY timeout (bug 3419321).
            // Register-access failures are still fatal.
            match self.poll(GSP + 0xf4, 0x80000000, 0x80000000, 150) {
                Ok(()) | Err(TIMEOUT) => {}
                Err(e) => return Err(e),
            }
        }
        for value in [1, 0] {
            self.mask(GSP + 0x3c0, 1, value)?;
            for _ in 0..10 {
                self.read(GSP + 0x3c0)?;
            }
        }
        if self.turing {
            self.poll(GSP + 0x10c, 6, 0, WAIT_US)?;
        } else {
            self.poll(GSP + 0xf4, 0x1000, 0, WAIT_US)?;
            if riscv {
                self.write(GSP + 0x1668, 0x111)?;
                return Ok(());
            }
            if self.read(GSP + 0xf4)? & 0x400 != 0 && self.read(GSP + 0x1668)? & 0x10 != 0 {
                self.write(GSP + 0x1668, 0)?;
                self.poll(GSP + 0x1668, 1, 1, WAIT_US)?;
            }
        }
        let chip = self.read(0)?;
        self.write(GSP + 0x84, chip)
    }
    fn start(&mut self, base: u32) -> core::result::Result<(), NvStatus> {
        let reg = if self.read(base + 0x100)? & 0x40 != 0 {
            0x130
        } else {
            0x100
        };
        self.write(base + reg, 2)
    }
    fn resume(&mut self, libos: u64, app_version: u32) -> core::result::Result<(), NvStatus> {
        self.reset(true)?;
        self.io.checkpoint(Checkpoint::RiscvReset);
        self.write(GSP + 0x40, libos as u32)?;
        self.write(GSP + 0x44, (libos >> 32) as u32)?;
        self.start(SEC2)?;
        self.poll(0x1180f8, 0x04000000, 0x04000000, WAIT_US)?;
        if self.read(SEC2 + 0x40)? != 0 {
            return Err(TIMEOUT);
        }
        self.write(GSP + 0x80, app_version)?;
        let (reg, mask) = if self.turing {
            (0x1240, 1)
        } else {
            (0x1388, 0x80)
        };
        if self.read(GSP + reg)? & mask == 0 {
            return Err(NvStatus(0x55)); // R620 NV_ERR_NOT_READY
        }
        self.io.checkpoint(Checkpoint::RiscvResumed);
        Ok(())
    }
}

// The shared HS executor keeps the current profiles' wire/register ordering.
// This adapter adds the retained checked TU/GA HAL calls and error propagation;
// no second DMA/PKC loader implementation or obsolete queue code is imported.
impl<T: BootIo> HsFalconIo for Executor<'_, T> {
    fn rd(&mut self, reg: u32) -> core::result::Result<u32, u32> {
        self.read(reg).map_err(|s| s.0)
    }
    fn wr(&mut self, reg: u32, value: u32) -> core::result::Result<(), u32> {
        self.write(reg, value).map_err(|s| s.0)
    }
    fn poll(&mut self, reg: u32, mask: u32, value: u32) -> core::result::Result<(), u32> {
        Executor::poll(self, reg, mask, value, WAIT_US).map_err(|s| s.0)
    }
    fn wait_processor_suspend(&mut self) -> core::result::Result<(), u32> {
        Executor::poll(self, GSP + 0x40, 0x80000000, 0x80000000, WAIT_US).map_err(|s| s.0)
    }
    fn falcon_reset(&mut self) -> core::result::Result<(), u32> {
        self.reset(false).map_err(|s| s.0)?;
        self.io.checkpoint(Checkpoint::FalconReset);
        Ok(())
    }
    fn start_cpu(&mut self) -> core::result::Result<(), u32> {
        self.start(GSP).map_err(|s| s.0)
    }
    fn wait_for_halt(&mut self) -> core::result::Result<(), u32> {
        Executor::poll(self, GSP + 0x100, 0x10, 0x10, WAIT_US).map_err(|s| s.0)?;
        self.io.checkpoint(Checkpoint::FalconHalted);
        Ok(())
    }
    fn aperture_restored(&mut self) {
        self.io.checkpoint(Checkpoint::ApertureRestored);
    }
    fn core_resume(&mut self) -> core::result::Result<(), u32> {
        self.resume(self.libos, self.app_version).map_err(|s| s.0)
    }
}

/// Execute a previously parsed boot event with checked MMIO. The caller owns
/// serialization and stops the transport on failure. Resume/MMU events are
/// notifications and must be handled separately by the caller.
pub fn execute(
    io: &mut impl BootIo,
    turing: bool,
    event: Event<'_>,
    libos: u64,
    app_version: u32,
    bootloader: &[u8],
    bootloader_tag: u32,
) -> core::result::Result<(), NvStatus> {
    // Revalidate public plan fields before any device write.
    match event {
        Event::Generic(g)
            if turing
                && g.descriptor.len() == DESC_BYTES
                && g.ctx_dma < 8
                && crate::le::idx::u32(g.descriptor, 32) == g.ctx_dma
                && (4..=6).contains(&g.aperture)
                && !bootloader.is_empty()
                && bootloader.len() <= 0x10000
                && bootloader.len() & 255 == 0
                && bootloader_tag <= 0xffff => {}
        Event::Hs(h) if !turing => {
            h.imem.validate().map_err(|_| NvStatus::INVALID_ARGUMENT)?;
            h.dmem.validate().map_err(|_| NvStatus::INVALID_ARGUMENT)?;
            if h.imem.command != 0x614 || ![0x600, 0x10600].contains(&h.dmem.command) {
                return Err(NvStatus::INVALID_ARGUMENT);
            }
        }
        _ => return Err(NvStatus::INVALID_ARGUMENT),
    }
    let mut e = Executor {
        io,
        turing,
        libos,
        app_version,
    };
    if let Event::Hs(h) = event {
        let params = HsBinaryParams {
            imem_phys_addr: h.imem.physical,
            dmem_phys_addr: h.dmem.physical,
            ucode_imem_va: h.imem.offset,
            ucode_imem_pa: h.imem.destination,
            ucode_imem_size: h.imem.bytes,
            ucode_dmem_va: if h.dmem.command == 0x600 {
                u32::MAX
            } else {
                h.dmem.offset
            },
            ucode_dmem_pa: h.dmem.destination,
            ucode_dmem_size: h.dmem.bytes,
            hs_sig_dmem_addr: h.signature,
            engine_id_mask: h.engine_mask,
            ucode_id: h.ucode_id,
        };
        return gsp_gmc::exec_hs_binary(&mut e, &params).map_err(NvStatus);
    }
    gsp_gmc::prepare_falcon_binary(&mut e).map_err(NvStatus)?;
    let restore = match event {
        Event::Generic(g) => {
            let cfg = GSP + 0x600 + g.ctx_dma * 4;
            let old = e.read(cfg)?;
            let blocks = e.read(GSP + 0x108)? & 0x1ff;
            let dst = blocks
                .checked_sub((bootloader.len() / 256) as u32)
                .filter(|&b| b < 256)
                .ok_or(NvStatus::INVALID_ARGUMENT)?
                << 8;
            e.write(cfg, (old & !7) | g.aperture)?;
            e.write(GSP + 0x1c0, 1 << 24)?;
            for word in g.descriptor.as_chunks::<4>().0 {
                e.write(GSP + 0x1c4, crate::le::idx::u32(word, 0))?;
            }
            e.write(GSP + 0x180, dst | 1 << 24)?;
            for (i, word) in bootloader.as_chunks::<4>().0.iter().enumerate() {
                if i % 64 == 0 {
                    e.write(GSP + 0x188, bootloader_tag + (i / 64) as u32)?;
                }
                e.write(GSP + 0x184, crate::le::idx::u32(word, 0))?;
            }
            e.write(GSP + 0x104, bootloader_tag << 8)?;
            Some((cfg, old))
        }
        _ => unreachable!(),
    };
    e.write(GSP + 0x40, 0xfe)?;
    gsp_gmc::finish_falcon_binary(&mut e, restore).map_err(NvStatus)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    fn message(command: u32, payload: &[u8]) -> (GmcApiHeader, &[u8]) {
        (
            GmcApiHeader {
                command,
                size: payload.len() as u32,
                sequence: 17,
                param: 0,
            },
            payload,
        )
    }
    fn parse_event(message: (GmcApiHeader, &[u8]), turing: bool) -> Result<Event<'_>> {
        super::parse_event(message.0, message.1, turing)
    }
    fn set(p: &mut [u8], off: usize, v: u32) {
        p[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn generic() -> [u8; GENERIC_BYTES] {
        let mut p = [0; GENERIC_BYTES];
        set(&mut p, 32, 4);
        set(&mut p, 84, 84);
        set(&mut p, 88, 2);
        p
    }
    fn hs() -> [u8; HS_BYTES] {
        let mut p = [0; HS_BYTES];
        set(&mut p, 0, 0x12340000);
        set(&mut p, 8, 0x56780000);
        for (off, val) in [
            (32, 0x200),
            (36, 0x100),
            (40, 0x200),
            (44, u32::MAX),
            (48, 0x300),
            (52, 0x100),
            (56, 0x40),
            (60, 1),
            (64, 2),
        ] {
            set(&mut p, off, val);
        }
        p
    }

    #[test]
    fn current_transport_extent_flags_and_full_event_sequence() {
        use super::super::gsp_rpc::{GMCAPI_HEADER_COMMAND_FLAGS_RESPONSE, NVDM_TYPE_GMCAPI};
        let p = generic();
        let mut record = [0; GMCAPI_HEADER_BYTES + GENERIC_BYTES + 1];
        let length = record.len() - 1;
        let header = GmcApiHeader::request(
            EXEC_GENERIC_BOOTLOADER,
            p.len() as u32,
            0x8000000000000017,
            0,
        );
        header.encode(&mut record).unwrap();
        record[GMCAPI_HEADER_BYTES..length].copy_from_slice(&p);
        assert_eq!(
            gsp_gmc::classify_status_record(
                NVDM_TYPE_GMCAPI,
                &record[..length],
                EXEC_GENERIC_BOOTLOADER,
                0x17
            ),
            gsp_gmc::StatusRecord::GmcEvent {
                command: EXEC_GENERIC_BOOTLOADER,
                size: p.len() as u32
            }
        );
        assert_eq!(parse_record(&record[..length], true).unwrap().0, header);
        for end in 0..length {
            assert!(parse_record(&record[..end], true).is_err(), "end={end}");
        }
        assert!(parse_record(&record, true).is_err()); // stale suffix is not event data
        for flags in [GMCAPI_HEADER_COMMAND_FLAGS_RESPONSE, 0x02000000, 0xff000000] {
            let mut bad = header;
            bad.command |= flags;
            bad.encode(&mut record).unwrap();
            assert!(parse_record(&record[..length], true).is_err());
        }
        let mut bad = header;
        bad.param = 1;
        bad.encode(&mut record).unwrap();
        assert!(parse_record(&record[..length], true).is_err());
    }

    #[test]
    fn notification_payloads_cannot_be_executed_as_boot_requests() {
        let mut bytes = [0; GMCAPI_HEADER_BYTES + 8];
        let h = GmcApiHeader::request(RESUME_DONE, 8, 0x8000000000000000, 0);
        h.encode(&mut bytes).unwrap();
        bytes[GMCAPI_HEADER_BYTES..].copy_from_slice(&0xfedcba9876543210u64.to_le_bytes());
        let event = parse_record(&bytes, true).unwrap().1;
        assert_eq!(event, Event::ResumeDone(0xfedcba9876543210));
        let mut io = Io::default();
        assert_eq!(
            execute(&mut io, true, event, 0, 0, &[], 0),
            Err(NvStatus::INVALID_ARGUMENT)
        );
        assert_eq!(io.count, 0);
        GmcApiHeader::request(MMU_FAULT_QUEUED, 0, 0, 0)
            .encode(&mut bytes)
            .unwrap();
        assert_eq!(
            parse_record(&bytes[..GMCAPI_HEADER_BYTES], false)
                .unwrap()
                .1,
            Event::MmuFaultQueued
        );
        assert!(parse_record(&bytes, false).is_err());
    }

    #[test]
    fn requests_are_not_replies_and_architecture_routing_is_strict() {
        let g = generic();
        let h = hs();
        for (cmd, p, turing) in [
            (EXEC_GENERIC_BOOTLOADER, g.as_slice(), true),
            (EXEC_HS_BINARY, h.as_slice(), false),
        ] {
            assert!(parse_event(message(cmd, p), turing).is_ok());
            assert!(parse_event(message(cmd, p), !turing).is_err());
            assert!(parse_event(
                message(
                    cmd | super::super::gsp_rpc::GMCAPI_HEADER_COMMAND_FLAGS_RESPONSE,
                    p
                ),
                turing
            )
            .is_err());
            let mut m = message(cmd, p);
            m.0.param = 8;
            assert!(parse_event(m, turing).is_err());
            for end in 0..p.len() {
                assert!(parse_event(message(cmd, &p[..end]), turing).is_err());
            }
        }
    }

    #[test]
    fn generic_dma_index_size_and_aperture_are_checked() {
        for (space, cache, expected) in [
            (2, 999, Some(4)),
            (1, 0, Some(5)),
            (1, 1, Some(6)),
            (1, 2, None),
            (0, 0, None),
        ] {
            let mut p = generic();
            set(&mut p, 88, space);
            set(&mut p, 92, cache);
            let event = parse_event(message(EXEC_GENERIC_BOOTLOADER, &p), true);
            match expected {
                Some(aperture) => {
                    assert!(matches!(event, Ok(Event::Generic(g)) if g.aperture == aperture))
                }
                None => assert!(event.is_err()),
            }
        }
        for (off, bad) in [(32, 8), (84, 80)] {
            let mut p = generic();
            set(&mut p, off, bad);
            assert!(parse_event(message(EXEC_GENERIC_BOOTLOADER, &p), true).is_err());
        }
    }

    #[test]
    fn dma_tag_mode_and_unrepresentable_addresses() {
        let mut p = hs();
        let Event::Hs(h) = parse_event(message(EXEC_HS_BINARY, &p), false).unwrap() else {
            panic!()
        };
        assert_eq!((h.dmem.offset, h.dmem.command), (0, 0x600));
        set(&mut p, 44, 0x1000);
        let Event::Hs(h) = parse_event(message(EXEC_HS_BINARY, &p), false).unwrap() else {
            panic!()
        };
        assert_eq!((h.dmem.offset, h.dmem.command), (0x1000, 0x10600));
        for (off, bad) in [
            (0, 1),
            (4, 0x20000),
            (32, 1),
            (32, 0xffffff00),
            (36, 0x1000000),
            (40, 0x101),
            (48, 1),
            (52, 1),
        ] {
            let mut p = hs();
            set(&mut p, off, bad);
            assert!(
                parse_event(message(EXEC_HS_BINARY, &p), false).is_err(),
                "offset={off}"
            );
        }
    }

    #[derive(Default)]
    struct Io {
        time: u64,
        count: usize,
        fail: usize,
        stall: Option<u32>,
        override_read: Option<(u32, u32)>,
        writes: Vec<(u32, u32)>,
        checkpoints: Vec<(Checkpoint, usize, usize)>,
    }
    impl RegisterIo for Io {
        fn read32(&mut self, r: u32) -> core::result::Result<u32, NvStatus> {
            self.count += 1;
            if self.count == self.fail {
                return Err(IO_ERROR);
            }
            if let Some((reg, value)) = self.override_read {
                if reg == r {
                    return Ok(value);
                }
            }
            if self.stall == Some(r) {
                return Ok(0);
            }
            Ok(match r {
                0x110040 => 0x80000000,
                0x1100f4 => 0x80000400,
                0x111668 => 0x11,
                0x110108 => 0x100,
                0x110100 | 0x840100 => 0x50, // alias enable and halted
                0x110118 => 2,
                0x1180f8 => 0x04000000,
                0x111240 => 1,
                0x111388 => 0x80,
                0x110610 => 0xdead0003,
                _ => 0,
            })
        }
        fn write32(&mut self, r: u32, v: u32) -> core::result::Result<(), NvStatus> {
            self.count += 1;
            if self.count == self.fail {
                return Err(IO_ERROR);
            }
            self.writes.push((r, v));
            Ok(())
        }
    }
    impl BootIo for Io {
        fn now_us(&self) -> u64 {
            self.time
        }
        fn delay_us(&mut self, us: u32) {
            self.time += u64::from(us).max(100_000);
        }
        fn checkpoint(&mut self, point: Checkpoint) {
            self.checkpoints
                .push((point, self.count, self.writes.len()));
        }
    }
    fn run(io: &mut Io, turing: bool) -> core::result::Result<(), NvStatus> {
        let g = generic();
        let h = hs();
        let (cmd, p) = if turing {
            (EXEC_GENERIC_BOOTLOADER, g.as_slice())
        } else {
            (EXEC_HS_BINARY, h.as_slice())
        };
        let e = parse_event(message(cmd, p), turing).unwrap();
        execute(io, turing, e, 0x12345678000, 42, &[0; 512], 0xfd)
    }

    #[test]
    fn invalid_mmio_and_published_resume_statuses_are_preserved() {
        for turing in [true, false] {
            for value in [u32::MAX, 0xbadf0001] {
                let mut io = Io {
                    override_read: Some((GSP + 0x40, value)),
                    ..Default::default()
                };
                assert_eq!(run(&mut io, turing), Err(IO_ERROR));
                assert_eq!(io.count, 1);
                assert!(io.writes.is_empty());
            }
            let mut io = Io {
                override_read: Some((SEC2 + 0x40, 7)),
                ..Default::default()
            };
            assert_eq!(run(&mut io, turing), Err(TIMEOUT));
            assert!(!io.writes.contains(&(GSP + 0x80, 42)));
            let reg = GSP + if turing { 0x1240 } else { 0x1388 };
            let mut io = Io {
                override_read: Some((reg, 0)),
                ..Default::default()
            };
            assert_eq!(run(&mut io, turing), Err(NvStatus(0x55)));
            assert_ne!(
                io.checkpoints.last().map(|v| v.0),
                Some(Checkpoint::RiscvResumed)
            );
        }
    }

    #[test]
    fn success_restores_turing_aperture_and_resumes_with_libos_arguments() {
        for turing in [true, false] {
            let mut io = Io::default();
            run(&mut io, turing).unwrap();
            let tail = &io.writes[io.writes.len() - 4..];
            assert_eq!(
                tail,
                [
                    (GSP + 0x40, 0x45678000),
                    (GSP + 0x44, 0x123),
                    (SEC2 + 0x130, 2),
                    (GSP + 0x80, 42)
                ]
            );
            if turing {
                assert_eq!(
                    io.writes
                        .iter()
                        .filter(|&&(r, _)| r == GSP + 0x610)
                        .copied()
                        .collect::<Vec<_>>(),
                    [(GSP + 0x610, 0xdead0004), (GSP + 0x610, 0xdead0003)]
                );
            } else {
                let d = io
                    .writes
                    .iter()
                    .filter(|&&(r, _)| {
                        [0x110110, 0x110128, 0x110114, 0x11011c, 0x110118].contains(&r)
                    })
                    .copied()
                    .collect::<Vec<_>>();
                assert_eq!(
                    d,
                    [
                        (0x110110, 0x123400),
                        (0x110128, 0),
                        (0x110114, 0x100),
                        (0x11011c, 0x200),
                        (0x110118, 0x614),
                        (0x110114, 0x200),
                        (0x11011c, 0x300),
                        (0x110118, 0x614),
                        (0x110110, 0x567800),
                        (0x110128, 0),
                        (0x110114, 0x300),
                        (0x11011c, 0),
                        (0x110118, 0x600)
                    ]
                );
            }
        }
    }

    #[test]
    fn every_mmio_failure_is_returned_and_stops_further_access() {
        for turing in [true, false] {
            let mut io = Io::default();
            run(&mut io, turing).unwrap();
            for fail in 1..=io.count {
                let mut broken = Io {
                    fail,
                    ..Default::default()
                };
                assert_eq!(
                    run(&mut broken, turing),
                    Err(IO_ERROR),
                    "turing={turing} call={fail}"
                );
                assert_eq!(broken.count, fail);
                assert!(broken.checkpoints.iter().all(|&(_, count, _)| count < fail));
                assert!(io.checkpoints.starts_with(&broken.checkpoints));
            }
        }
    }

    #[test]
    fn checkpoints_preserve_reset_loader_restore_resume_order() {
        for turing in [true, false] {
            let mut io = Io::default();
            run(&mut io, turing).unwrap();
            assert_eq!(
                io.checkpoints.iter().map(|v| v.0).collect::<Vec<_>>(),
                [
                    Checkpoint::FalconReset,
                    Checkpoint::FalconHalted,
                    Checkpoint::ApertureRestored,
                    Checkpoint::RiscvReset,
                    Checkpoint::RiscvResumed,
                ]
            );
            let end = |i: usize| io.checkpoints[i].2;
            // First reset has completed, loader has not started yet.
            assert!(!io.writes[..end(0)].iter().any(|&(r, _)| r == GSP + 0x130));
            assert!(io.writes[end(0)..end(1)].contains(&(GSP + 0x130, 2)));
            assert_eq!(
                &io.writes[end(1)..end(2)],
                if turing {
                    &[(GSP + 0x610, 0xdead0003)][..]
                } else {
                    &[]
                }
            );
            assert!(io.writes[end(2)..end(3)]
                .iter()
                .any(|&(r, _)| r == GSP + 0x3c0));
            assert!(!io.writes[..end(3)].iter().any(|&(r, _)| r == SEC2 + 0x130));
            assert!(io.writes[end(3)..end(4)].contains(&(SEC2 + 0x130, 2)));
            assert_eq!(end(4), io.writes.len());
        }
    }

    #[test]
    fn suspend_dma_halt_and_resume_timeouts_are_bounded() {
        for (turing, reg) in [
            (true, GSP + 0x40),
            (false, GSP + 0x118),
            (true, GSP + 0x100),
            (false, 0x1180f8),
        ] {
            let mut io = Io {
                stall: Some(reg),
                ..Default::default()
            };
            assert_eq!(run(&mut io, turing), Err(TIMEOUT));
            assert!(io.time <= WAIT_US + 200_000);
            if reg == GSP + 0x40 {
                assert!(io.writes.is_empty());
            }
            if reg != 0x1180f8 {
                assert!(!io.writes.iter().any(|&(r, _)| r == SEC2 + 0x130));
            }
        }
    }
}
