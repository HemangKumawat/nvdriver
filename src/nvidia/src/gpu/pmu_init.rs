//! Legacy GV100 PMU initialization message on the DMEM queue route.
use super::pmu_command_memory::CommandMemory;
use nv_rs_abi::NvStatus;

const HEADER: usize = 4;
const INIT_UNIT: u8 = 0x0f;
const INIT_PAYLOAD: usize = 0x23;
pub const MAX_FRAME: usize = u8::MAX as usize;

pub trait DmemInitIo {
    fn read_tail(&mut self) -> Result<u32, NvStatus>;
    fn read_dmem(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), NvStatus>;
    /// Write the bootstrap message tail register after the DMEM reads.
    fn publish_tail(&mut self, tail: u32) -> Result<(), NvStatus>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Queue {
    pub index: u8,
    pub physical_index: u8,
    pub offset: u32,
    pub bytes: u32,
}

pub struct Init {
    pub queues: [Queue; 3],
    pub command_memory: CommandMemory,
    /// Firmware field copied into the Falcon descriptor by _nv028435rm.
    pub falcon_value: u16,
    /// Optional extended data consumed by the firmware timer route.
    pub timer_config: Option<[u8; 20]>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Read(NvStatus),
    InvalidFrame,
    Firmware(u8),
    InvalidDmem,
    CommandMemory(NvStatus),
    TailUncertain(NvStatus),
    AlreadyReceived,
}

/// The instance belongs to one boot epoch and is serialized with firmware
/// service. Discard it only after the owner quiesces and resets the Falcon.
#[derive(Default)]
pub struct Receiver {
    acknowledged: bool,
    uncertain_tail: Option<NvStatus>,
}

impl Receiver {
    /// The caller selects the DMEM route and confirms the bootstrap message is
    /// pending using the same PMU's readiness/interrupt service.
    pub fn receive(
        &mut self,
        io: &mut (impl DmemInitIo + ?Sized),
        dmem_bytes: u32,
        scratch: &mut [u8; MAX_FRAME],
    ) -> Result<Init, Error> {
        if let Some(status) = self.uncertain_tail {
            return Err(Error::TailUncertain(status));
        }
        if self.acknowledged {
            return Err(Error::AlreadyReceived);
        }
        let tail = io.read_tail().map_err(Error::Read)?;
        checked_end(tail, HEADER as u32, dmem_bytes)?;
        io.read_dmem(tail, &mut scratch[..HEADER])
            .map_err(Error::Read)?;
        let length = usize::from(scratch[1]);
        if scratch[0] != INIT_UNIT || length < HEADER + INIT_PAYLOAD {
            return Err(Error::InvalidFrame);
        }
        let next_tail = checked_end(tail, (length as u32).next_multiple_of(4), dmem_bytes)?;
        io.read_dmem(tail + HEADER as u32, &mut scratch[HEADER..length])
            .map_err(Error::Read)?;

        // Validate the whole layout before writing the tail so an invalid
        // firmware message cannot publish a partial set of queue owners.
        let init = decode(&scratch[HEADER..length], dmem_bytes)?;
        if let Err(status) = io.publish_tail(next_tail) {
            self.uncertain_tail = Some(status);
            return Err(Error::TailUncertain(status));
        }
        self.acknowledged = true;
        Ok(init)
    }
}

fn decode(payload: &[u8], dmem_bytes: u32) -> Result<Init, Error> {
    if payload[2] != 0 {
        return Err(Error::InvalidFrame);
    }
    if payload[0x22] != 0 {
        return Err(Error::Firmware(payload[0x22]));
    }
    let word = |offset| crate::le::idx::u16(payload, offset);
    let mut offset = u32::from(word(0x18));
    let mut queues = [Queue {
        index: 0,
        physical_index: 0,
        offset: 0,
        bytes: 0,
    }; 3];
    // _nv052414rm configures three adjacent queues, in logical order.
    for (queue, (index, physical_index, length_offset)) in
        queues
            .iter_mut()
            .zip([(0, 0, 0x10), (1, 1, 0x12), (2, 0, 0x14)])
    {
        let bytes = u32::from(word(length_offset));
        let end = checked_end(offset, bytes, dmem_bytes.min(0x10000))?;
        if !bytes.is_multiple_of(4) {
            return Err(Error::InvalidDmem);
        }
        *queue = Queue {
            index,
            physical_index,
            offset,
            bytes,
        };
        offset = end;
    }
    let pool_offset = u32::from(word(0x1c));
    let pool_bytes = u32::from(word(0x1e));
    let pool_end = pool_offset
        .checked_add(pool_bytes)
        .ok_or(Error::InvalidDmem)?;
    if pool_end > dmem_bytes
        || (pool_bytes != 0 && pool_offset < offset && pool_end > queues[0].offset)
    {
        return Err(Error::InvalidDmem);
    }
    Ok(Init {
        queues,
        command_memory: CommandMemory::new(pool_offset, pool_bytes)
            .map_err(Error::CommandMemory)?,
        falcon_value: word(0x20),
        timer_config: payload
            .get(0x24..0x38)
            .and_then(|data| <[u8; 20]>::try_from(data).ok()),
    })
}

fn checked_end(offset: u32, bytes: u32, limit: u32) -> Result<u32, Error> {
    if !offset.is_multiple_of(4) || bytes == 0 {
        return Err(Error::InvalidDmem);
    }
    offset
        .checked_add(bytes)
        .filter(|&end| end <= limit)
        .ok_or(Error::InvalidDmem)
}

#[cfg(test)]
#[path = "pmu_init_tests.rs"]
mod tests;
