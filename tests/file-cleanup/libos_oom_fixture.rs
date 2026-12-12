//! Execute the actual native LibOS builder against dirty, faultable CPU backing.
extern crate nv_rs_core;
use nv_rs_core::dma::BackendError as Errno;
use nv_rs_core::gpu::{ga10x_gsp as fw, gsp_gmc, msgq_gmc};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ptr;
use std::rc::Rc;

const GSP_PAGE: u64 = fw::GSP_PAGE;
const QUEUE_BYTES: u64 = 3 * GSP_PAGE;
const EIO: i32 = -5;
#[allow(dead_code)] // Also compile the original red case before the shared allocator exists.
const EINVAL: i32 = -22;

fn fw_errno(_: fw::Error) -> i32 { -22 }

#[derive(Default)]
struct State {
    calls: usize,
    fail: usize,
    pages: BTreeMap<u64, Vec<u8>>,
    flushed: Vec<u64>,
    published: bool,
    expected_instance: u32,
    monitor_published: bool,
}
struct LinuxDma(Rc<RefCell<State>>);
impl LinuxDma {
    fn step(&self) -> Result<(), i32> {
        let mut s = self.0.borrow_mut();
        s.calls += 1;
        if s.calls == s.fail { Err(-5) } else { Ok(()) }
    }
    // Also compile the unmodified baseline, which has no OOM initialization fence.
    #[allow(dead_code)]
    fn flush_backing(&self, backing: &u64) -> Result<(), Errno> {
        self.step().map_err(Errno)?;
        self.0.borrow_mut().flushed.push(*backing);
        Ok(())
    }
    unsafe fn shared_cpu_ptr(&self, _: &u64, _: &u64) -> Result<(*mut u8, usize), Errno> {
        // Exercise the builder's supported uncached-CPU-pointer path; no MMIO.
        Err(Errno(-5))
    }
}
#[derive(Clone, Copy, Default)]
struct DmaBuf { backing: u64, mapping: u64 }
impl DmaBuf {
    fn alloc_into(&mut self, dma: &mut LinuxDma, bytes: u64) -> Result<(), i32> {
        assert_eq!(self.backing, 0);
        dma.step()?;
        let mut s = dma.0.borrow_mut();
        self.backing = 0x1000_0000 + s.pages.len() as u64 * 0x100_0000;
        self.mapping = self.backing;
        assert!(s.pages.insert(self.backing, vec![0xa5; bytes as usize]).is_none());
        Ok(())
    }
    fn addr(&self) -> u64 { self.mapping }
    fn write(&self, dma: &mut LinuxDma, offset: u64, bytes: &[u8]) -> Result<(), i32> {
        dma.step()?;
        let mut s = dma.0.borrow_mut();
        for e in bytes.chunks_exact(fw::LIBOS_ARG_BYTES) {
            if fw::rd64(e, 0).unwrap() == fw::libos_id8(b"OOMRPT") {
                let pa = fw::rd64(e, 8).unwrap();
                assert_eq!(fw::rd64(e, 16).unwrap(), 16 * 1024);
                assert_eq!(&e[24..], &[1, 1, 0, 0, 0, 0, 0, 0]);
                assert_eq!(s.pages[&pa], vec![0; 16 * 1024]);
                assert!(s.flushed.contains(&pa), "publication before checked initialization fence");
                s.published = true;
            }
        }
        if bytes.len() == 4096 && bytes.starts_with(b"GSP ") {
            // Exact published 615/620/621 GSP_ARGUMENTS_CACHED offsets, not
            // the builder's selected accessor. Validate before backing publication.
            let pa = fw::rd64(bytes, 0x88).unwrap();
            assert_eq!(fw::rd64(bytes, 0x90).unwrap(), 4096);
            assert_eq!(s.pages[&pa], vec![0; 4096]);
            assert!(s.flushed.contains(&pa), "monitor published before checked initialization fence");
            assert_eq!(fw::rd32(bytes, 0x64).unwrap(), s.expected_instance, "GPU instance was not carried to firmware");
            assert_eq!(fw::rd64(bytes, gsp_gmc::rm_args::bindata()).unwrap(), 0x1234_0000);
            assert_eq!(fw::rd64(bytes, gsp_gmc::rm_args::bindata() + 8).unwrap(), 0x556000);
            assert!(bytes[gsp_gmc::rm_args::bytes()..].iter().all(|&b| b == 0));
            s.monitor_published = true;
        }
        let page = s.pages.get_mut(&self.backing).unwrap();
        page[offset as usize..offset as usize + bytes.len()].copy_from_slice(bytes);
        Ok(())
    }
}
struct PciRegIo<'a>(*const LinuxDma, Option<&'a Cell<bool>>);
impl msgq_gmc::Regs for PciRegIo<'_> {
    fn read(&mut self, _: u32) -> u32 { panic!("queue initialization must not read MMIO"); }
    fn write(&mut self, reg: u32, value: u32) {
        if !self.try_write(reg, value) {
            if let Some(failed) = self.1 { failed.set(true); }
        }
    }
    fn try_write(&mut self, reg: u32, value: u32) -> bool {
        assert_eq!((reg, value), (0x110c00, 0));
        unsafe { &*self.0 }.step().is_ok()
    }
}
struct Ga10xGsp {
    dma: LinuxDma,
    libos: DmaBuf,
    logs: [DmaBuf; 8],
    shm: DmaBuf,
    rmargs: DmaBuf,
    oom_report: DmaBuf,
    rm_state_monitor: DmaBuf,
    mq: msgq_gmc::Msgq,
    ucodes_radix3: DmaBuf,
    ucodes_len: u64,
    #[allow(dead_code)] // Baseline hardcodes zero instead of reading this field.
    runtime_instance: u32,
    pci: *const LinuxDma,
    tearing_down: bool,
    teardown_write_failed: Cell<bool>,
    elem: *mut u8,
    shm_cpu: *mut u8,
    shm_bytes: usize,
    queues: fw::Queues,
    gmc: bool,
    turing: bool,
}
impl Ga10xGsp {
    fn tu_falcons(&self) -> bool { self.turing }
    fn note(&self, _: &[u8], _: u64, _: u64, _: u64, _: u64) {}
    fn error(&self, _: &[u8], _: u64, _: u64, _: u64, _: u64) {}
}
include!("libos_oom_production.inc");

fn run(profile: Option<usize>, turing: bool, instance: u32, fail: usize) -> usize {
    nv_rs_core::profile::select(profile);
    let state = Rc::new(RefCell::new(State { fail, expected_instance: instance, ..Default::default() }));
    let pci_dma = LinuxDma(state.clone());
    let mut scratch = vec![0x5a; fw::MAX_ELEMENT_BYTES];
    let mut g = Ga10xGsp {
        dma: LinuxDma(state.clone()), libos: DmaBuf::default(), logs: [DmaBuf::default(); 8],
        shm: DmaBuf::default(), rmargs: DmaBuf::default(), oom_report: DmaBuf::default(),
        rm_state_monitor: DmaBuf::default(), mq: msgq_gmc::Msgq::new(),
        ucodes_radix3: DmaBuf { backing: 0, mapping: 0x1234_0000 }, ucodes_len: 0x556000,
        runtime_instance: instance, pci: &pci_dma,
        tearing_down: false, teardown_write_failed: Cell::new(false),
        elem: scratch.as_mut_ptr(), shm_cpu: ptr::null_mut(), shm_bytes: 0,
        queues: fw::Queues::new(QUEUE_BYTES), gmc: profile.is_some(), turing,
    };
    let result = g.libos_init();
    let s = state.borrow();
    if fail != 0 {
        assert_eq!(result, Err(-5), "profile={profile:?} failure={fail}");
        assert_eq!(s.calls, fail, "continued after failure");
    } else {
        assert_eq!(result, Ok(()));
        assert_eq!(s.monitor_published, profile.is_some());
        let args = &s.pages[&g.libos.addr()];
        let logs = if profile.is_some() { LOGS_GMC.len() } else if turing { 2 } else { 3 };
        let rmarg = &args[logs * 32..(logs + 1) * 32];
        assert_eq!(fw::rd64(rmarg, 0).unwrap(), fw::libos_id8(b"RMARGS"));
        assert_eq!(fw::rd64(rmarg, 8).unwrap(), g.rmargs.addr());
        let entry = &args[(logs + 1) * 32..(logs + 2) * 32];
        if profile == Some(1) {
            assert_eq!(fw::rd64(entry, 0).unwrap(), fw::libos_id8(b"OOMRPT"), "R620 missing OOMRPT");
            assert_eq!(fw::rd64(entry, 8).unwrap(), g.oom_report.addr());
            assert_ne!(g.oom_report.addr(), 0);
            assert!(s.published);
            assert!(args[(logs + 2) * 32..].iter().all(|&b| b == 0));
        } else {
            assert_eq!(g.oom_report.addr(), 0);
            assert!(!s.published);
            assert!(args[(logs + 1) * 32..].iter().all(|&b| b == 0));
        }
    }
    // The actual owner holds partial backing through an error. This fixture
    // never pretends to prove GPU quiescence or executes the native destructor.
    if g.oom_report.addr() != 0 { assert!(s.pages.contains_key(&g.oom_report.addr())); }
    s.calls
}
fn main() {
    let mut runs = 0;
    for profile in [None, Some(1), Some(0), Some(2)] {
        for turing in [false, true] {
            for instance in [0, 1, 7] {
                let calls = run(profile, turing, instance, 0);
                runs += 1;
                for fail in 1..=calls { run(profile, turing, instance, fail); runs += 1; }
            }
        }
    }
    nv_rs_core::profile::select(None);
    println!("actual LibOS/OOM/monitor/queue builder: {runs} success/failure cases passed; CPU boundaries only");
}
