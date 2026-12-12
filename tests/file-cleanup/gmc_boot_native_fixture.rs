//! Production native event dispatch against CPU registers; no real PCI adapter.
extern crate nv_rs_abi;
extern crate nv_rs_core;
use nv_rs_abi::NvStatus;
use nv_rs_core::gpu::gsp_boot::GspFirmwareChipFamily as Family;
use nv_rs_core::gpu::gsp_image::GspFwRelease as Release;
use nv_rs_core::gpu::gsp_ucode::{FALCON_BL_CODE_SIZE, FALCON_BL_START_TAG};
use nv_rs_core::gpu::registers::RegisterIo;
use nv_rs_core::gpu::{ga10x_gsp as fw, gmcapi_boot, gsp_rpc};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
const EOPNOTSUPP: i32 = -95;
const EINVAL: i32 = -22;
const EIO: i32 = -5;
const ETIMEDOUT: i32 = -110;
const NV_ERR_TIMEOUT: u32 = 0x65;
const ELEM_PAYLOAD: usize = 0x18;
fn fw_errno(e: fw::Error) -> i32 {
    if e == fw::Error::Unsupported {
        EOPNOTSUPP
    } else {
        EINVAL
    }
}
#[derive(Default)]
struct Io {
    count: usize,
    fail: usize,
    time: u64,
    writes: Vec<(u32, u32)>,
}
struct PciRegIo<'a>(*mut c_void, Option<&'a Cell<bool>>);
impl RegisterIo for PciRegIo<'_> {
    fn read32(&mut self, r: u32) -> Result<u32, NvStatus> {
        let _ = self.1;
        let io = unsafe { &mut *self.0.cast::<Io>() };
        io.count += 1;
        if io.count == io.fail {
            return Err(NvStatus(0x40));
        }
        Ok(match r {
            0x110040 => 0x80000000,
            0x1100f4 => 0x80000400,
            0x111668 => 0x11,
            0x110108 => 0x100,
            0x110100 | 0x840100 => 0x50,
            0x110118 => 2,
            0x1180f8 => 0x04000000,
            0x111240 => 1,
            0x111388 => 0x80,
            _ => 0,
        })
    }
    fn write32(&mut self, r: u32, v: u32) -> Result<(), NvStatus> {
        let io = unsafe { &mut *self.0.cast::<Io>() };
        io.count += 1;
        if io.count == io.fail {
            return Err(NvStatus(0x40));
        }
        io.writes.push((r, v));
        Ok(())
    }
}
impl gmcapi_boot::BootIo for PciRegIo<'_> {
    fn now_us(&self) -> u64 {
        unsafe { (*self.0.cast::<Io>()).time }
    }
    fn delay_us(&mut self, us: u32) {
        unsafe {
            (*self.0.cast::<Io>()).time += u64::from(us).max(100_000);
        }
    }
}
struct DmaBuf(u64);
impl DmaBuf {
    fn addr(&self) -> u64 {
        self.0
    }
}
struct Ga10xGsp {
    gmc: bool,
    fw_family: Family,
    release: Release,
    elem: *mut u8,
    pci: *mut c_void,
    libos: DmaBuf,
    boot_app_version: u32,
    gmc_resume_flags: Option<u64>,
    running: bool,
    notes: RefCell<Vec<[u64; 4]>>,
    errors: RefCell<Vec<[u64; 4]>>,
}
impl Ga10xGsp {
    fn turing(&self) -> bool {
        fw::is_turing(self.fw_family)
    }
    fn teardown_writes(&self) -> Option<&Cell<bool>> {
        None
    }
    fn note(&self, _: &[u8], a: u64, b: u64, c: u64, d: u64) {
        self.notes.borrow_mut().push([a, b, c, d]);
    }
    fn error(&self, _: &[u8], a: u64, b: u64, c: u64, d: u64) {
        self.errors.borrow_mut().push([a, b, c, d]);
    }
}
include!("gmc_boot_production.inc");
fn packet(command: u32, payload: &[u8]) -> Vec<u8> {
    let mut v = vec![0xa5; fw::MAX_ELEMENT_BYTES];
    let total = ELEM_PAYLOAD + gsp_rpc::GMCAPI_HEADER_BYTES + payload.len();
    v[4..8].copy_from_slice(&(total as u32).to_le_bytes());
    gsp_rpc::GmcApiHeader::request(command, payload.len() as u32, 0x8000000000000017, 0)
        .encode(&mut v[ELEM_PAYLOAD..])
        .unwrap();
    v[ELEM_PAYLOAD + gsp_rpc::GMCAPI_HEADER_BYTES..total].copy_from_slice(payload);
    v
}
fn owner(v: &mut [u8], io: &mut Io, family: Family) -> Ga10xGsp {
    Ga10xGsp {
        gmc: true,
        fw_family: family,
        release: Release::V620_85_02,
        elem: v.as_mut_ptr(),
        pci: (io as *mut Io).cast(),
        libos: DmaBuf(0x12345678000),
        boot_app_version: 42,
        gmc_resume_flags: None,
        running: true,
        notes: RefCell::new(Vec::new()),
        errors: RefCell::new(Vec::new()),
    }
}
fn boot_payload(turing: bool) -> (u32, Vec<u8>) {
    let mut p = vec![0; if turing { 112 } else { 80 }];
    let pairs: &[(usize, u32)] = if turing {
        &[(32, 4), (84, 84), (88, 2)]
    } else {
        &[
            (0, 0x12340000),
            (8, 0x56780000),
            (32, 0x200),
            (36, 0x100),
            (40, 0x200),
            (44, u32::MAX),
            (48, 0x300),
            (52, 0x100),
        ]
    };
    for &(o, v) in pairs {
        p[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }
    (
        if turing {
            gmcapi_boot::EXEC_GENERIC_BOOTLOADER
        } else {
            gmcapi_boot::EXEC_HS_BINARY
        },
        p,
    )
}
fn main() {
    let mut cases = 0;
    for profile in [None, Some(0), Some(1), Some(2)] {
        nv_rs_core::profile::select(profile);
        for family in [
            Family::Tu10x,
            Family::Tu11x,
            Family::Ga10x,
            Family::Ga100,
            Family::Ad10x,
        ] {
            let mut packet = packet(gmcapi_boot::RESUME_DONE, &123u64.to_le_bytes());
            let mut io = Io::default();
            let mut g = owner(&mut packet, &mut io, family);
            let ok = profile == Some(1)
                && matches!(family, Family::Tu10x | Family::Tu11x | Family::Ga10x);
            assert_eq!(
                g.gmc_event_checked(gmcapi_boot::RESUME_DONE, 8),
                if ok { Ok(()) } else { Err(EOPNOTSUPP) }
            );
            assert_eq!(g.running, ok);
            assert_eq!(io.count, 0);
            assert_eq!(g.gmc_resume_flags, if ok { Some(123) } else { None });
            cases += 1;
        }
    }
    nv_rs_core::profile::select(Some(1));
    for family in [Family::Tu10x, Family::Tu11x, Family::Ga10x] {
        let (command, payload) = boot_payload(fw::is_turing(family));
        let mut good = packet(command, &payload);
        let mut io = Io::default();
        let mut g = owner(&mut good, &mut io, family);
        assert_eq!(g.gmc_event_checked(command, payload.len() as u32), Ok(()));
        assert!(g.running);
        assert!(g.errors.borrow().is_empty());
        assert_eq!(
            g.notes.borrow()[0],
            [
                u64::from(command),
                payload.len() as u64,
                0x8000000000000017,
                0
            ]
        );
        assert!(io.writes.contains(&(0x110080, 42)));
        cases += 1;
        for fail in 1..=io.count {
            let mut failed = packet(command, &payload);
            let mut broken = Io {
                fail,
                ..Default::default()
            };
            let mut g = owner(&mut failed, &mut broken, family);
            assert_eq!(g.gmc_event_checked(command, payload.len() as u32), Err(EIO));
            assert!(!g.running);
            assert_eq!(broken.count, fail);
            assert_eq!(g.libos.addr(), 0x12345678000);
            cases += 1;
        }
        for mutation in 0..7 {
            let mut bad = packet(command, &payload);
            let mut io = Io::default();
            let mut g = owner(&mut bad, &mut io, family);
            let mut argcmd = command;
            let mut argsize = payload.len() as u32;
            match mutation {
                0 => bad[4..8].copy_from_slice(&24u32.to_le_bytes()),
                1 => bad[ELEM_PAYLOAD..ELEM_PAYLOAD + 4]
                    .copy_from_slice(&(command | 0x1000000).to_le_bytes()),
                2 => bad[ELEM_PAYLOAD + 16..ELEM_PAYLOAD + 20].copy_from_slice(&1u32.to_le_bytes()),
                3 => argsize += 1,
                4 => argcmd += 1,
                5 => g.release = Release::V580_178_04,
                _ => bad[4..8].copy_from_slice(
                    &(ELEM_PAYLOAD as u32 + 40 + payload.len() as u32 - 1).to_le_bytes(),
                ),
            }
            assert!(g.gmc_event_checked(argcmd, argsize).is_err());
            assert!(!g.running);
            assert_eq!(io.count, 0);
            cases += 1;
        }
    }
    let mut v = packet(gmcapi_boot::MMU_FAULT_QUEUED, &[]);
    let mut io = Io::default();
    let mut g = owner(&mut v, &mut io, Family::Ga10x);
    assert_eq!(
        g.gmc_event_checked(gmcapi_boot::MMU_FAULT_QUEUED, 0),
        Err(EIO)
    );
    assert!(!g.running);
    assert_eq!(io.count, 0);
    cases += 1;
    println!("{cases} actual native event selection, failure and stop cases passed");
}
