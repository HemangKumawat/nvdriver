//! Owned coherent system-memory instance backing. All CPU commits target an
//! unpublished block. Flush/freeze does not install a channel or invalidate TLB.
use super::ramin::{PdbWords, Word};
use crate::dma::{self, Handle, Manager, Pin, PinFailure, PinKind, SystemMemoryBackend};
const BYTES: u64 = 4096;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Empty,
    Writable,
    Staged,
    Flushed,
    Frozen,
    RecoveryRequired,
    Closing,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    State,
    InvalidPatch,
    Dma(dma::Error),
}
impl From<dma::Error> for Error {
    fn from(e: dma::Error) -> Self {
        Self::Dma(e)
    }
}
#[derive(Clone, Copy, Debug)]
pub struct VaLimit {
    pub offset: u32,
    pub value: u64,
}
#[derive(Clone, Copy, Debug)]
pub struct Update {
    pub pdb: PdbWords,
    pub va_limit: Option<VaLimit>,
    pub ats: Option<Word>,
    pub magic: Option<Word>,
}
#[derive(Clone, Copy)]
struct Patch {
    offset: u32,
    len: u8,
    data: [u8; 8],
}
impl Patch {
    const EMPTY: Self = Self {
        offset: 0,
        len: 0,
        data: [0; 8],
    };
    fn word(word: Word) -> Self {
        let mut data = [0; 8];
        crate::le::idx::put_u32(&mut data, 0, word.value);
        Self {
            offset: word.offset,
            len: 4,
            data,
        }
    }
}
#[must_use = "instance pin must remain held while any GPU/channel references this block"]
#[derive(Debug)]
pub struct InstancePin {
    pin: Pin,
}
pub struct UnpublishedInstance<B: SystemMemoryBackend, const N: usize> {
    manager: Manager<B, N>,
    handle: Option<Handle>,
    state: State,
    restore_state: State,
    journal: [Patch; 5],
    changed: [bool; 5],
    count: usize,
}
impl<B: SystemMemoryBackend, const N: usize> UnpublishedInstance<B, N> {
    #[inline(always)]
    pub fn new(manager: Manager<B, N>) -> Self {
        Self {
            manager,
            handle: None,
            state: State::Empty,
            restore_state: State::Empty,
            journal: [Patch::EMPTY; 5],
            changed: [false; 5],
            count: 0,
        }
    }
    pub fn state(&self) -> State {
        self.state
    }
    pub fn initialize(&mut self) -> Result<(), Error> {
        if self.state != State::Empty {
            return Err(Error::State);
        }
        let h = match self.manager.allocate(BYTES, BYTES) {
            Ok(h) => h,
            Err(f) => {
                self.handle = f.retained;
                if f.retained.is_some() {
                    self.state = State::Closing;
                }
                return Err(Error::Dma(f.error));
            }
        };
        self.handle = Some(h);
        self.state = State::Closing;
        if !self.manager.info(h)?.backing.coherent {
            return Err(Error::Dma(dma::Error::InvalidMapping));
        }
        for offset in (0..BYTES).step_by(64) {
            self.manager.write_cpu(h, offset, &[0; 64])?;
        }
        self.state = State::Writable;
        Ok(())
    }
    fn handle(&self) -> Result<Handle, Error> {
        self.handle.ok_or(Error::State)
    }
    /// All ranges and old contents are checked before the first store. A failed
    /// store may have copied a prefix: its old bytes remain in the recovery log.
    pub fn commit(&mut self, update: Update) -> Result<(), Error> {
        if !matches!(self.state, State::Writable | State::Staged | State::Flushed) {
            return Err(Error::State);
        }
        let mut patches = [Patch::EMPTY; 5];
        let mut count = 0;
        if let Some(v) = update.va_limit {
            let mut data = [0; 8];
            crate::le::idx::put_u64(&mut data, 0, v.value);
            patches[count] = Patch {
                offset: v.offset,
                len: 8,
                data,
            };
            count += 1;
        }
        patches[count] = Patch::word(update.pdb.high);
        count += 1;
        patches[count] = Patch::word(update.pdb.low);
        count += 1;
        for word in [update.ats, update.magic].into_iter().flatten() {
            patches[count] = Patch::word(word);
            count += 1;
        }
        self.commit_patches(&patches[..count])
    }
    /// Bounded ordered word transaction for the actual instance owner. All
    /// offsets/overlaps are validated before reads or writes; failed stores
    /// retain the original rollback journal just like the PDB update path.
    pub fn commit_words(&mut self, words: &[Word]) -> Result<(), Error> {
        if words.is_empty() || words.len() > 5 {
            return Err(Error::InvalidPatch);
        }
        let mut patches = [Patch::EMPTY; 5];
        for (patch, word) in patches.iter_mut().zip(words) {
            *patch = Patch::word(*word);
        }
        self.commit_patches(&patches[..words.len()])
    }
    fn commit_patches(&mut self, patches: &[Patch]) -> Result<(), Error> {
        if !matches!(self.state, State::Writable | State::Staged | State::Flushed) {
            return Err(Error::State);
        }
        let count = patches.len();
        for (i, p) in patches.iter().enumerate() {
            if u64::from(p.offset) + u64::from(p.len) > BYTES || p.offset % u32::from(p.len) != 0 {
                return Err(Error::InvalidPatch);
            }
            for other in &patches[..i] {
                if p.offset < other.offset + u32::from(other.len)
                    && other.offset < p.offset + u32::from(p.len)
                {
                    return Err(Error::InvalidPatch);
                }
            }
        }
        let h = self.handle()?;
        for (i, p) in patches.iter().enumerate() {
            let mut old = *p;
            self.manager
                .read_cpu(h, u64::from(p.offset), &mut old.data[..p.len as usize])?;
            self.journal[i] = old;
        }
        self.restore_state = if self.state == State::Flushed {
            State::Staged
        } else {
            self.state
        };
        self.count = count;
        super::fill_slice(&mut self.changed, false);
        self.state = State::RecoveryRequired;
        for (i, p) in patches.iter().enumerate() {
            self.changed[i] = true;
            self.manager
                .write_cpu(h, u64::from(p.offset), &p.data[..p.len as usize])?;
        }
        super::fill_slice(&mut self.changed, false);
        self.count = 0;
        self.state = State::Staged;
        Ok(())
    }
    pub fn recover(&mut self) -> Result<(), Error> {
        if self.state != State::RecoveryRequired {
            return Err(Error::State);
        }
        let h = self.handle()?;
        for i in (0..self.count).rev() {
            if self.changed[i] {
                let p = self.journal[i];
                self.manager
                    .write_cpu(h, u64::from(p.offset), &p.data[..p.len as usize])?;
                self.changed[i] = false;
            }
        }
        self.count = 0;
        self.state = self.restore_state;
        Ok(())
    }
    /// Linux implementation performs a real full CPU fence for coherent sysmem,
    /// then DMA release ordering. VRAM/sysmembar is outside this owner's domain.
    pub fn flush_system_memory(&mut self) -> Result<(), Error> {
        if self.state != State::Staged {
            return Err(Error::State);
        }
        let h = self.handle()?;
        self.manager.flush_system_memory(h)?;
        self.manager.sync_for_device(h, 0, BYTES)?;
        self.state = State::Flushed;
        Ok(())
    }
    pub fn dma_address(&self) -> Result<u64, Error> {
        if !matches!(self.state, State::Flushed | State::Frozen) {
            return Err(Error::State);
        }
        self.manager
            .info(self.handle()?)?
            .mapping
            .map(|m| m.address)
            .ok_or(Error::Dma(dma::Error::NotMapped))
    }
    pub fn freeze(&mut self) -> Result<InstancePin, Error> {
        if self.state != State::Flushed {
            return Err(Error::State);
        }
        let pin = self.manager.pin(self.handle()?, PinKind::GpuMapping)?;
        self.state = State::Frozen;
        Ok(InstancePin { pin })
    }
    /// Caller must have removed all hardware references and completed GPU work.
    /// Kernel wrapper exposes this operation as unsafe at its hardware boundary.
    pub fn thaw_after_quiescence(&mut self, pin: InstancePin) -> Result<(), (Error, InstancePin)> {
        if self.state != State::Frozen {
            return Err((Error::State, pin));
        }
        match self.manager.unpin(pin.pin) {
            Ok(()) => {
                self.state = State::Flushed;
                Ok(())
            }
            Err(PinFailure { error, pin }) => Err((Error::Dma(error), InstancePin { pin })),
        }
    }
    pub fn read_unpublished(&mut self, offset: u64, bytes: &mut [u8]) -> Result<(), Error> {
        if matches!(self.state, State::Empty | State::Frozen | State::Closing) {
            return Err(Error::State);
        }
        let h = self.handle()?;
        self.manager.read_cpu(h, offset, bytes).map_err(Error::Dma)
    }
    /// No GPU references can exist unless frozen; pending CPU recovery may be
    /// discarded by freeing this unpublished allocation. Failure retains owner.
    pub fn drain(&mut self) -> Result<(), Error> {
        if self.state == State::Frozen {
            return Err(Error::State);
        }
        self.state = State::Closing;
        if let Some(h) = self.handle {
            self.manager.free(h)?;
            self.handle = None;
        }
        self.manager.release_all()?;
        Ok(())
    }
    pub fn backend_mut_if_empty(&mut self) -> Result<&mut B, Error> {
        self.manager.backend_mut_if_empty().map_err(Error::Dma)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::dma::{
        Backend, BackendError, Backing, Constraints, CpuAccess, CpuAccessBackend, DeviceMapping,
    };
    use std::{cell::RefCell, rc::Rc, vec::Vec};
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Event {
        Write(u64),
        Flush,
        Sync,
        Unmap,
        Free,
    }
    struct Memory {
        bytes: [u8; 4096],
        events: Vec<Event>,
        writes: usize,
        fail_write: Option<usize>,
        fail_all_writes: bool,
        fail_flush: bool,
        fail_sync: bool,
        fail_free: bool,
    }
    struct BackendMock(Rc<RefCell<Memory>>);
    impl Backend for BackendMock {
        fn allocate(&mut self, bytes: u64, alignment: u64) -> Result<Backing, BackendError> {
            Ok(Backing {
                token: 1,
                cpu_token: 1,
                bytes,
                alignment,
                coherent: true,
            })
        }
        fn map(&mut self, b: &Backing) -> Result<DeviceMapping, BackendError> {
            Ok(DeviceMapping {
                token: 1,
                address: 0x12345000,
                bytes: b.bytes,
            })
        }
        fn sync_for_device(
            &mut self,
            _: &Backing,
            _: &DeviceMapping,
            _: u64,
            _: u64,
        ) -> Result<(), BackendError> {
            let mut m = self.0.borrow_mut();
            m.events.push(Event::Sync);
            if m.fail_sync {
                Err(BackendError(-5))
            } else {
                Ok(())
            }
        }
        fn sync_for_cpu(
            &mut self,
            _: &Backing,
            _: &DeviceMapping,
            _: u64,
            _: u64,
        ) -> Result<(), BackendError> {
            Ok(())
        }
        fn unmap(&mut self, _: &Backing, _: &DeviceMapping) -> Result<(), BackendError> {
            self.0.borrow_mut().events.push(Event::Unmap);
            Ok(())
        }
        fn release(&mut self, _: &Backing) -> Result<(), BackendError> {
            let mut m = self.0.borrow_mut();
            m.events.push(Event::Free);
            if m.fail_free {
                Err(BackendError(-5))
            } else {
                Ok(())
            }
        }
    }
    impl CpuAccessBackend for BackendMock {
        fn read_cpu(
            &mut self,
            _: CpuAccess<'_>,
            offset: u64,
            out: &mut [u8],
        ) -> Result<(), BackendError> {
            out.copy_from_slice(
                &self.0.borrow().bytes[offset as usize..offset as usize + out.len()],
            );
            Ok(())
        }
        fn write_cpu(
            &mut self,
            _: CpuAccess<'_>,
            offset: u64,
            data: &[u8],
        ) -> Result<(), BackendError> {
            let mut m = self.0.borrow_mut();
            m.events.push(Event::Write(offset));
            m.writes += 1;
            if m.fail_all_writes || m.fail_write == Some(m.writes) {
                let half = data.len() / 2;
                m.bytes[offset as usize..offset as usize + half].copy_from_slice(&data[..half]);
                return Err(BackendError(-5));
            }
            m.bytes[offset as usize..offset as usize + data.len()].copy_from_slice(data);
            Ok(())
        }
    }
    impl SystemMemoryBackend for BackendMock {
        fn flush_system_memory(&mut self, _: CpuAccess<'_>) -> Result<(), BackendError> {
            let mut m = self.0.borrow_mut();
            m.events.push(Event::Flush);
            if m.fail_flush {
                Err(BackendError(-5))
            } else {
                Ok(())
            }
        }
    }
    fn setup() -> (UnpublishedInstance<BackendMock, 1>, Rc<RefCell<Memory>>) {
        let memory = Rc::new(RefCell::new(Memory {
            bytes: [0x99; 4096],
            events: Vec::new(),
            writes: 0,
            fail_write: None,
            fail_all_writes: false,
            fail_flush: false,
            fail_sync: false,
            fail_free: false,
        }));
        let manager = Manager::new(
            BackendMock(memory.clone()),
            Constraints {
                dma_bits: 40,
                max_segment_bytes: 4096,
                segment_boundary_mask: u64::MAX,
            },
        )
        .unwrap();
        let mut b = UnpublishedInstance::new(manager);
        b.initialize().unwrap();
        memory.borrow_mut().events.clear();
        memory.borrow_mut().writes = 0;
        (b, memory)
    }
    fn update() -> Update {
        Update {
            pdb: PdbWords {
                high: Word {
                    offset: 516,
                    value: 0x123,
                },
                low: Word {
                    offset: 512,
                    value: 0x45678c36,
                },
            },
            va_limit: Some(VaLimit {
                offset: 520,
                value: 0x1fffffffffff,
            }),
            ats: Some(Word {
                offset: 540,
                value: 0x80000007,
            }),
            magic: Some(Word {
                offset: 544,
                value: 0x12345678,
            }),
        }
    }
    #[test]
    fn actual_memory_order_and_explicit_flush_freeze_gates() {
        let (mut b, m) = setup();
        assert!(m.borrow().bytes.iter().all(|v| *v == 0));
        b.commit(update()).unwrap();
        assert_eq!(
            &m.borrow().events[..],
            &[
                Event::Write(520),
                Event::Write(516),
                Event::Write(512),
                Event::Write(540),
                Event::Write(544)
            ]
        );
        assert_eq!(b.state(), State::Staged);
        assert!(b.freeze().is_err());
        assert!(b.dma_address().is_err());
        b.flush_system_memory().unwrap();
        assert_eq!(&m.borrow().events[5..], &[Event::Flush, Event::Sync]);
        assert_eq!(b.dma_address(), Ok(0x12345000));
        let pin = b.freeze().unwrap();
        assert!(b.commit(update()).is_err());
        assert!(b.read_unpublished(0, &mut [0; 4]).is_err());
        assert!(b.drain().is_err());
        b.thaw_after_quiescence(pin).unwrap();
        b.drain().unwrap();
        assert_eq!(&m.borrow().events[7..], &[Event::Unmap, Event::Free]);
    }
    #[test]
    fn each_partial_cpu_write_is_recovered_including_failed_word() {
        for failure in 1..=5 {
            let (mut b, m) = setup();
            m.borrow_mut().fail_write = Some(failure);
            assert!(b.commit(update()).is_err());
            assert_eq!(b.state(), State::RecoveryRequired);
            assert!(b.freeze().is_err());
            assert!(b.dma_address().is_err());
            b.recover().unwrap();
            assert!(m.borrow().bytes.iter().all(|v| *v == 0));
            assert_eq!(b.state(), State::Writable);
            b.drain().unwrap();
        }
    }
    #[test]
    fn rollback_failure_retains_journal_and_restored_flush_must_be_repeated() {
        let (mut b, m) = setup();
        b.commit(update()).unwrap();
        b.flush_system_memory().unwrap();
        let old = m.borrow().bytes;
        m.borrow_mut().fail_write = Some(7);
        let mut next = update();
        next.pdb.high.value = 0x777;
        assert!(b.commit(next).is_err());
        m.borrow_mut().fail_all_writes = true;
        assert!(b.recover().is_err());
        assert_eq!(b.state(), State::RecoveryRequired);
        m.borrow_mut().fail_all_writes = false;
        b.recover().unwrap();
        assert_eq!(m.borrow().bytes, old);
        assert_eq!(b.state(), State::Staged);
        assert!(b.freeze().is_err());
        b.flush_system_memory().unwrap();
        b.drain().unwrap();
    }
    #[test]
    fn flush_and_free_failures_retain_ownership_without_false_publication() {
        let (mut b, m) = setup();
        b.commit(update()).unwrap();
        m.borrow_mut().fail_flush = true;
        assert!(b.flush_system_memory().is_err());
        assert_eq!(b.state(), State::Staged);
        assert!(b.freeze().is_err());
        m.borrow_mut().fail_flush = false;
        m.borrow_mut().fail_sync = true;
        assert!(b.flush_system_memory().is_err());
        assert_eq!(b.state(), State::Staged);
        m.borrow_mut().fail_sync = false;
        b.flush_system_memory().unwrap();
        m.borrow_mut().fail_free = true;
        assert!(b.drain().is_err());
        assert_eq!(b.state(), State::Closing);
        assert!(b.commit(update()).is_err());
        m.borrow_mut().fail_free = false;
        b.drain().unwrap();
        assert_eq!(
            m.borrow()
                .events
                .iter()
                .filter(|&&e| e == Event::Unmap)
                .count(),
            1
        );
    }
    #[test]
    fn malformed_updates_do_not_write_and_foreign_pins_are_retained() {
        let (mut b, m) = setup();
        let mut u = update();
        u.ats = Some(Word {
            offset: 512,
            value: 1,
        });
        assert_eq!(b.commit(u), Err(Error::InvalidPatch));
        assert!(m.borrow().events.is_empty());
        u = update();
        u.pdb.high.offset = 4096;
        assert_eq!(b.commit(u), Err(Error::InvalidPatch));
        b.commit(update()).unwrap();
        b.flush_system_memory().unwrap();
        let pin = b.freeze().unwrap();
        let (mut other, _) = setup();
        other.commit(update()).unwrap();
        other.flush_system_memory().unwrap();
        let other_pin = other.freeze().unwrap();
        let (error, pin) = other.thaw_after_quiescence(pin).unwrap_err();
        assert_eq!(error, Error::Dma(dma::Error::Stale));
        assert_eq!(other.state(), State::Frozen);
        b.thaw_after_quiescence(pin).unwrap();
        other.thaw_after_quiescence(other_pin).unwrap();
        b.drain().unwrap();
        other.drain().unwrap();
    }
    #[test]
    fn ordered_word_batch_rejects_aliases_and_retains_partial_write_journal() {
        let (mut b, m) = setup();
        let words = [
            Word {
                offset: 0x218,
                value: 0xfeed1200,
            },
            Word {
                offset: 0x220,
                value: 0x98765432,
            },
        ];
        assert_eq!(
            b.commit_words(&[words[0], words[0]]),
            Err(Error::InvalidPatch)
        );
        assert_eq!(b.commit_words(&[]), Err(Error::InvalidPatch));
        assert_eq!(
            b.commit_words(&[Word {
                offset: 0x219,
                value: 0
            }]),
            Err(Error::InvalidPatch)
        );
        assert!(m.borrow().events.is_empty());
        m.borrow_mut().fail_write = Some(2);
        assert!(b.commit_words(&words).is_err());
        assert_eq!(b.state(), State::RecoveryRequired);
        assert!(b.freeze().is_err());
        b.recover().unwrap();
        assert!(m.borrow().bytes.iter().all(|v| *v == 0));
        b.commit_words(&words).unwrap();
        assert_eq!(
            &m.borrow().bytes[0x218..0x21c],
            &0xfeed1200u32.to_le_bytes()
        );
        assert_eq!(
            &m.borrow().bytes[0x220..0x224],
            &0x98765432u32.to_le_bytes()
        );
        b.drain().unwrap();
    }
}
