//! The normal GV100 host-RM PMU command transaction and sequence table.
use super::{
    pmu_command_memory::{Allocation, CommandMemory},
    pmu_dmem::{read_command, write_command},
    pmu_init::Init,
    pmu_queue::{Error as QueueError, Publisher},
    registers::RegisterIo,
};
use nv_rs_abi::NvStatus;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Ticket {
    pub sequence: u8,
    pub cookie: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Submitted {
    pub ticket: Ticket,
    pub offset: u32,
}

pub struct Request<'a> {
    pub queue: u8,
    pub payload: &'a [u8],
    pub output_bytes: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Rejected(NvStatus),
    SequencesBusy,
    MemoryBusy,
    QueueFull,
    DeadlineExpired,
    PublisherFaulted(NvStatus),
    InFlight(Submitted, NvStatus),
    HeadUncertain(Submitted, NvStatus),
}

#[derive(Clone, Copy)]
struct Entry {
    cookie: u32,
    offset: u32,
    input_bytes: u16,
    phase: Phase,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Free,
    Reserved,
    TransferFailed,
    Staged,
    Published,
    Cancelled,
}

pub struct Pending<'a> {
    ticket: Ticket,
    request: Request<'a>,
    reservation_bytes: u16,
}

const SEQUENCE_COUNT: u8 = 64;

/// Owned by one serialized boot epoch. Admission and firmware dispatch share
/// this table. Reset can discard it after quiescing the old Falcon.
pub struct Sequences {
    entries: [Entry; SEQUENCE_COUNT as usize],
    last: u8,
    next_cookie: u32,
}

impl Default for Sequences {
    fn default() -> Self {
        Self {
            entries: [Entry {
                cookie: 0,
                offset: 0,
                input_bytes: 0,
                phase: Phase::Free,
            }; SEQUENCE_COUNT as usize],
            last: 0,
            next_cookie: 0,
        }
    }
}

impl Sequences {
    fn reserve(&mut self) -> Option<Ticket> {
        // _nv028648rm starts at the successor of the last allocated index.
        let sequence = (1..=SEQUENCE_COUNT)
            .map(|distance| (self.last + distance) % SEQUENCE_COUNT)
            .find(|&index| self.entries[usize::from(index)].phase == Phase::Free)?;
        self.last = sequence;
        let cookie = self.next_cookie;
        self.next_cookie = cookie.wrapping_add(1);
        Some(Ticket { sequence, cookie })
    }

    pub fn begin<'a>(
        &mut self,
        publisher: &Publisher,
        request: Request<'a>,
    ) -> Result<Pending<'a>, Error> {
        if let Some(status) = publisher.uncertain_head() {
            return Err(Error::PublisherFaulted(status));
        }
        let input_bytes = u16::try_from(request.payload.len())
            .ok()
            .filter(|_| request.payload.len() >= 2 && request.payload[1] != 0 && request.queue < 2)
            .ok_or(Error::Rejected(NvStatus::INVALID_ARGUMENT))?;
        let reservation_bytes = input_bytes
            .checked_add(request.output_bytes)
            .ok_or(Error::Rejected(NvStatus::INVALID_ARGUMENT))?;
        let ticket = self.reserve().ok_or(Error::SequencesBusy)?;
        self.entries[usize::from(ticket.sequence)] = Entry {
            cookie: ticket.cookie,
            offset: 0,
            input_bytes,
            phase: Phase::Reserved,
        };
        Ok(Pending {
            ticket,
            request,
            reservation_bytes,
        })
    }

    fn entry_mut(&mut self, ticket: Ticket) -> Result<&mut Entry, NvStatus> {
        self.entries
            .get_mut(usize::from(ticket.sequence))
            .filter(|entry| entry.phase != Phase::Free && entry.cookie == ticket.cookie)
            .ok_or(NvStatus(0x40))
    }

    /// Reserve and transfer once. A busy pool preserves the sequence.
    pub fn stage(
        &mut self,
        memory: &mut CommandMemory,
        registers: &mut impl RegisterIo,
        pending: &Pending<'_>,
    ) -> Result<(), Error> {
        let entry = self.entry_mut(pending.ticket).map_err(Error::Rejected)?;
        if entry.phase != Phase::Reserved {
            return Err(Error::Rejected(NvStatus(0x40)));
        }
        entry.offset = match memory.allocate(pending.reservation_bytes) {
            Allocation::Allocated { offset } => offset,
            Allocation::Pending => return Err(Error::MemoryBusy),
            Allocation::Rejected(status) => return Err(Error::Rejected(status)),
        };
        entry.phase = Phase::TransferFailed;
        write_command(registers, memory, entry.offset, pending.request.payload)
            .map_err(Error::Rejected)?;
        entry.phase = Phase::Staged;
        Ok(())
    }

    /// Full queues retain the staged payload and sequence for the next attempt.
    pub fn publish(
        &mut self,
        init: &Init,
        publisher: &mut Publisher,
        registers: &mut impl RegisterIo,
        pending: &Pending<'_>,
    ) -> Result<Submitted, Error> {
        if let Some(status) = publisher.uncertain_head() {
            return Err(Error::PublisherFaulted(status));
        }
        let entry = self.entry_mut(pending.ticket).map_err(Error::Rejected)?;
        if entry.phase != Phase::Staged {
            return Err(Error::Rejected(NvStatus(0x40)));
        }
        let submitted = Submitted {
            ticket: pending.ticket,
            offset: entry.offset,
        };
        let payload = pending.request.payload;
        let frame = descriptor(payload[0], payload[1], submitted);
        match publisher.publish(
            registers,
            init.queues[usize::from(pending.request.queue)],
            &frame,
        ) {
            Ok(()) => {
                entry.phase = Phase::Published;
                Ok(submitted)
            }
            Err(QueueError::HeadUncertain(status)) => {
                entry.phase = Phase::Published;
                Err(Error::HeadUncertain(submitted, status))
            }
            Err(QueueError::Full) => Err(Error::QueueFull),
            Err(QueueError::Unpublished(status)) => Err(Error::Rejected(status)),
        }
    }

    pub fn discard(
        &mut self,
        memory: &mut CommandMemory,
        pending: Pending<'_>,
    ) -> Result<(), NvStatus> {
        let entry = self.entry_mut(pending.ticket)?;
        match entry.phase {
            Phase::Reserved => {}
            Phase::Staged | Phase::TransferFailed => memory.release(entry.offset)?,
            _ => return Err(NvStatus(0x40)),
        }
        entry.phase = Phase::Free;
        Ok(())
    }

    /// Execute one nonblocking attempt and discard a proven unpublished command.
    pub fn submit(
        &mut self,
        init: &mut Init,
        publisher: &mut Publisher,
        registers: &mut impl RegisterIo,
        request: Request<'_>,
    ) -> Result<Submitted, Error> {
        let pending = self.begin(publisher, request)?;
        let result = self
            .stage(&mut init.command_memory, registers, &pending)
            .and_then(|()| self.publish(init, publisher, registers, &pending));
        if matches!(result, Err(error) if !matches!(error, Error::HeadUncertain(..))) {
            self.discard(&mut init.command_memory, pending)
                .map_err(Error::Rejected)?;
        }
        result
    }

    /// The scoped reply dispatcher serializes retirement with this check.
    /// Tickets must come from a successful publication in the current epoch.
    pub fn reply_retired(&self, ticket: Ticket) -> bool {
        self.entries
            .get(usize::from(ticket.sequence))
            .is_some_and(|entry| entry.phase == Phase::Free || entry.cookie != ticket.cookie)
    }

    /// Cancel host delivery without releasing firmware-owned DMEM.
    pub fn cancel(&mut self, ticket: Ticket) -> Result<(), NvStatus> {
        let entry = self.entry_mut(ticket)?;
        if entry.phase != Phase::Published {
            return Err(NvStatus(0x40));
        }
        entry.phase = Phase::Cancelled;
        Ok(())
    }

    pub fn is_cancelled(&self, sequence: u8) -> bool {
        self.entries
            .get(usize::from(sequence))
            .is_some_and(|entry| entry.phase == Phase::Cancelled)
    }

    /// Snapshot the response before its command reservation is retired.
    /// Extended replies with bit 1 set use the fixed status-header size.
    pub fn read_reply<'a>(
        &self,
        registers: &mut impl RegisterIo,
        memory: &CommandMemory,
        sequence: u8,
        flags: u8,
        scratch: &'a mut [u8],
    ) -> Result<&'a [u8], NvStatus> {
        let entry = self
            .entries
            .get(usize::from(sequence))
            .filter(|entry| entry.phase == Phase::Published)
            .ok_or(NvStatus(0xffff))?;
        let bytes = if flags & 2 != 0 {
            16
        } else {
            usize::from(entry.input_bytes)
        };
        if bytes < 6 {
            return Err(NvStatus::INVALID_ARGUMENT);
        }
        let reply = scratch.get_mut(..bytes).ok_or(NvStatus(0x1a))?;
        read_command(registers, memory, entry.offset, reply)?;
        Ok(reply)
    }

    /// Invoke the completion for a validated firmware response before freeing
    /// its DMEM allocation. The caller owns message framing, status decoding,
    /// output copying and reply admission, and serializes dispatch with submit.
    /// A failing callback preserves the command for explicit recovery.
    pub fn retire(
        &mut self,
        memory: &mut CommandMemory,
        sequence: u8,
        complete: impl FnOnce(Submitted) -> Result<(), NvStatus>,
    ) -> Result<(), NvStatus> {
        let entry = self
            .entries
            .get_mut(usize::from(sequence))
            .ok_or(NvStatus(0xffff))?;
        if !matches!(entry.phase, Phase::Published | Phase::Cancelled)
            || !memory.contains_command(entry.offset, 1)
        {
            return Err(NvStatus(0xffff));
        }
        complete(Submitted {
            ticket: Ticket {
                sequence,
                cookie: entry.cookie,
            },
            offset: entry.offset,
        })?;
        memory.release(entry.offset)?;
        entry.phase = Phase::Free;
        Ok(())
    }
}

fn descriptor(unit: u8, size: u8, command: Submitted) -> [u8; 12] {
    let mut out = [
        size,
        12,
        1,
        command.ticket.sequence,
        0,
        unit,
        0,
        0,
        0,
        0,
        0,
        0,
    ];
    crate::le::idx::put_u32(&mut out, 8, command.offset);
    out
}

#[cfg(test)]
#[path = "pmu_sequence_tests.rs"]
mod tests;
