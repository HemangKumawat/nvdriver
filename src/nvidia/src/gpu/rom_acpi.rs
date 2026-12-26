//! Original000306 ACPI candidate assembly, with actual timeout policy and
//! narrow _ROM reads. Candidate publication remains the caller's source order.
use super::{
    rom_cache::Storage,
    rom_validate::{self, SafetyError},
    timeout,
};
use nv_rs_abi::NvStatus;
pub const CAPACITY: usize = 0x80000;
/// Actual selected049576 OS operation. Returned NVstatus is the real _ROM
/// result; outer Err denotes an unavailable/failed owning service.
pub trait Read {
    fn read(&mut self, offset: u32, destination: &mut [u8]) -> Result<NvStatus, NvStatus>;
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Bounds,
    Storage,
    Service(NvStatus),
    IterationLimit,
}
impl From<SafetyError> for Error {
    fn from(_: SafetyError) -> Self {
        Self::Bounds
    }
}
fn checked(a: usize, b: usize) -> Result<usize, Error> {
    a.checked_add(b)
        .filter(|n| *n <= u32::MAX as usize)
        .ok_or(Error::Bounds)
}
fn put(record: &mut [u8; 88], at: usize, value: u32) {
    crate::le::idx::put_u32(record, at, value);
}
fn allocation<S: Storage>(storage: &mut S, size: usize) -> Result<Option<S::Buffer>, Error> {
    match storage.allocate(size) {
        Ok(mut buffer) => {
            if buffer.as_ref().len() != size || buffer.as_mut().len() != size {
                storage.free(buffer);
                return Err(Error::Storage);
            }
            Ok(Some(buffer))
        }
        Err(_) => Ok(None),
    }
}
/// The owning caller supplies its current allocation/capacity and optional
/// already-visible primary image in that same allocation. Timeout Session/Data
/// and Io must describe this actual GPU+1e08/default policy, never a no-op clock.
#[allow(clippy::too_many_arguments)]
pub fn acquire<S: Storage, R: Read, T: timeout::Io>(
    storage: &mut S,
    output: &mut Option<S::Buffer>,
    declared: &mut usize,
    primary: Option<usize>,
    packed_pci: u32,
    platform_92b: bool,
    diagnostics: &mut [u8; 88],
    reader: &mut R,
    session: &mut timeout::Session,
    time: &mut T,
) -> Result<NvStatus, Error> {
    let limit = session.begin(time).map_err(Error::Service)?.get();
    if output.is_none() || *declared == 0 || *declared > u32::MAX as usize {
        diagnostics[0] = 0x21;
        return Ok(NvStatus(0xffff));
    }
    if let Some(bytes) = primary.filter(|n| *n != 0) {
        if output.as_ref().ok_or(Error::Storage)?.as_ref().len() < bytes {
            return Err(Error::Storage);
        }
        if *declared < bytes {
            let Some(mut next) = allocation(storage, bytes)? else {
                diagnostics[0] = 5;
                return Ok(NvStatus(0x51));
            };
            crate::le::idx::copy(
                next.as_mut(),
                &output.as_ref().ok_or(Error::Storage)?.as_ref()[..bytes],
            );
            storage.free(output.replace(next).ok_or(Error::Storage)?);
        }
        *declared = bytes;
        return Ok(NvStatus::OK);
    }
    let Some(mut scratch) = allocation(storage, CAPACITY)? else {
        diagnostics[0] = 5;
        return Ok(NvStatus(0x51));
    };
    let result = assemble(
        storage,
        output,
        declared,
        packed_pci,
        platform_92b,
        diagnostics,
        reader,
        session,
        time,
        limit,
        scratch.as_mut(),
    );
    storage.free(scratch);
    result
}
#[allow(clippy::too_many_arguments)]
fn assemble<S: Storage, R: Read, T: timeout::Io>(
    storage: &mut S,
    output: &mut Option<S::Buffer>,
    declared: &mut usize,
    packed_pci: u32,
    platform_92b: bool,
    diagnostics: &mut [u8; 88],
    reader: &mut R,
    session: &mut timeout::Session,
    time: &mut T,
    limit: u32,
    scratch: &mut [u8],
) -> Result<NvStatus, Error> {
    let mut source = 0usize;
    let mut budget = CAPACITY;
    let mut copied = 0usize;
    let mut last_start = 0usize;
    let mut graphics = false;
    let mut blocks = 0usize;
    let mut next_blocks = 0u32;
    for _ in 0..limit {
        let mut done = 0usize;
        while budget != 0 {
            let chunk = budget.min(4096);
            let rest = budget - chunk;
            let at = checked(source, done)?;
            let destination = scratch
                .get_mut(done..checked(done, chunk)?)
                .ok_or(Error::Bounds)?;
            let status = reader
                .read(at as u32, destination)
                .map_err(Error::Service)?;
            if status != NvStatus::OK {
                if status == timeout::EXPIRED {
                    return Ok(status);
                }
                return finalize(output, *declared, copied, last_start, graphics);
            }
            let mut remaining = rest;
            if done == 0 {
                let validation =
                    rom_validate::validate(scratch, packed_pci, 0x26, platform_92b, *diagnostics)?;
                *diagnostics = validation.diagnostics;
                if validation.status == NvStatus::OK {
                    // Original unsigned subtraction: a consumed extent smaller
                    // than the first chunk does not shorten the remaining read.
                    let desired = validation.consumed.wrapping_sub(chunk as u32) as usize;
                    remaining = remaining.min(desired);
                }
            }
            done = checked(done, chunk)?;
            budget = remaining;
        }
        let validation =
            rom_validate::validate(scratch, packed_pci, 0x27, platform_92b, *diagnostics)?;
        *diagnostics = validation.diagnostics;
        if validation.status != NvStatus::OK {
            if session.check(time, 0x394).map_err(Error::Service)? == timeout::EXPIRED {
                return Ok(timeout::EXPIRED);
            }
            return finalize(output, *declared, copied, last_start, graphics);
        }
        let consumed = validation.consumed as usize;
        let mut finished = false;
        if validation.image_types & 3 != 0 {
            let needed = checked(copied, consumed)?;
            if *declared < needed {
                let Some(mut next) = allocation(storage, needed)? else {
                    diagnostics[0] = 5;
                    return Ok(NvStatus(0x51));
                };
                let previous = output.as_ref().ok_or(Error::Storage)?.as_ref();
                crate::le::idx::copy(
                    next.as_mut().get_mut(..copied).ok_or(Error::Bounds)?,
                    previous.get(..copied).ok_or(Error::Bounds)?,
                );
                storage.free(output.replace(next).ok_or(Error::Storage)?);
                *declared = needed;
            }
            let data = output.as_mut().ok_or(Error::Storage)?.as_mut();
            crate::le::idx::copy(
                data.get_mut(copied..needed).ok_or(Error::Bounds)?,
                scratch.get(..consumed).ok_or(Error::Bounds)?,
            );
            let header = checked(
                copied,
                rom_validate::word(data, checked(copied, 0x18)? as u32)? as usize,
            )?;
            let original_last = rom_validate::byte(data, checked(header, 0x15)? as u32)?;
            blocks = rom_validate::word(data, checked(header, 0x10)? as u32)? as usize;
            graphics |= validation.image_types & 1 != 0;
            if rom_validate::dword(diagnostics, 0x4c)? == 0 {
                put(diagnostics, 0x4c, blocks as u32)
            }
            let (next, last, _) =
                rom_validate::npde(data, header as u32, next_blocks, original_last >> 7)?;
            next_blocks = next;
            let count = diagnostics[1] as usize;
            if count < 8 {
                diagnostics[2 + count] = last;
                put(diagnostics, 0xc + 4 * count, copied as u32);
                put(diagnostics, 0x2c + 4 * count, next_blocks);
                diagnostics[1] += 1;
            }
            last_start = copied;
            copied = needed;
            finished = original_last & 0x80 != 0;
        } else {
            let header = rom_validate::byte(scratch, 0x18)? as usize;
            if rom_validate::byte(scratch, checked(header, 0x15)? as u32)? & 0x80 != 0 {
                finished = true;
            }
        }
        if session.check(time, 0x394).map_err(Error::Service)? == timeout::EXPIRED {
            return Ok(timeout::EXPIRED);
        }
        if finished {
            return finalize(output, *declared, copied, last_start, graphics);
        }
        source = checked(source, consumed)?;
        budget = blocks.checked_mul(512).ok_or(Error::Bounds)?;
        if budget > scratch.len() {
            return Err(Error::Bounds);
        }
    }
    Err(Error::IterationLimit)
}
fn finalize<B: AsRef<[u8]> + AsMut<[u8]>>(
    output: &mut Option<B>,
    declared: usize,
    copied: usize,
    last_start: usize,
    graphics: bool,
) -> Result<NvStatus, Error> {
    if copied == 0 {
        return Ok(NvStatus(0xffff));
    }
    let data = output.as_mut().ok_or(Error::Storage)?.as_mut();
    let header = checked(
        last_start,
        rom_validate::word(data, checked(last_start, 0x18)? as u32)? as usize,
    )?;
    *data.get_mut(checked(header, 0x15)?).ok_or(Error::Bounds)? |= 0x80;
    if copied < declared {
        crate::le::idx::fill(data.get_mut(copied..declared).ok_or(Error::Bounds)?, 0xff);
    }
    Ok(if graphics {
        NvStatus::OK
    } else {
        NvStatus(0xffff)
    })
}

#[cfg(test)]
#[path = "../../../../tests/rom-fw-mock/acpi_time.rs"]
pub(super) mod acpi_time;
#[cfg(test)]
mod tests {
    extern crate std;
    use super::acpi_time as time;
    use super::*;
    use std::{vec, vec::Vec};
    struct AcpiCase {
        spec: [u32; 5],
        status: u32,
        declared: usize,
        digest: u64,
        diagnostics: [u8; 88],
        read_count: usize,
        read_digest: u64,
        requests: &'static [usize],
        freed: usize,
        out_changed: bool,
    }
    include!("rom_acpi_vectors.rs");
    struct Memory {
        requests: Vec<usize>,
        freed: usize,
    }
    impl Storage for Memory {
        type Buffer = Vec<u8>;
        fn allocate(&mut self, size: usize) -> Result<Vec<u8>, NvStatus> {
            self.requests.push(size);
            Ok(vec![0; size])
        }
        fn free(&mut self, _: Vec<u8>) {
            self.freed += 1;
        }
    }
    struct Source {
        data: Vec<u8>,
        fault: usize,
        reads: Vec<u8>,
    }
    impl Read for Source {
        fn read(&mut self, offset: u32, destination: &mut [u8]) -> Result<NvStatus, NvStatus> {
            self.reads.extend_from_slice(&offset.to_le_bytes());
            self.reads
                .extend_from_slice(&(destination.len() as u32).to_le_bytes());
            if self.fault != 0 && self.reads.len() / 8 == self.fault {
                return Ok(NvStatus(0xffff));
            }
            destination
                .copy_from_slice(&self.data[offset as usize..offset as usize + destination.len()]);
            Ok(NvStatus::OK)
        }
    }
    fn digest(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf29ce484222325, |s, b| {
            (s ^ u64::from(*b)).wrapping_mul(0x100000001b3)
        })
    }
    fn image(kind: u32) -> Vec<u8> {
        let mut data = vec![0; 512];
        data[..2].copy_from_slice(&0xaa55u16.to_le_bytes());
        data[0x18] = 0x40;
        data[0x40..0x44].copy_from_slice(&0x52494350u32.to_le_bytes());
        data[0x44..0x48].copy_from_slice(&0x1db510deu32.to_le_bytes());
        data[0x4f] = 3;
        data[0x50] = 1;
        data[0x55] = 0x80;
        // Exact same full image as existing supplied/PROM oracle fixtures.
        if kind != 5 {
            data[0x80..0x8c].copy_from_slice(&[0xff, 0xb8, b'B', b'I', b'T', 0, 0, 0, 12, 8, 2, 0]);
            data[0x8b] =
                0u8.wrapping_sub(data[0x80..0x8b].iter().fold(0u8, |s, b| s.wrapping_add(*b)));
            data[0x8c..0x90].copy_from_slice(&[b'B', 1, 22, 0]);
            data[0x90..0x94].copy_from_slice(&0x100u32.to_le_bytes());
            data[0x94..0x98].copy_from_slice(&[b'i', 1, 11, 0]);
            data[0x98..0x9c].copy_from_slice(&0x180u32.to_le_bytes());
            data[0x100..0x104].copy_from_slice(&0x12340001u32.to_le_bytes());
            data[0x180..0x184].copy_from_slice(&0x12340002u32.to_le_bytes());
        }
        data[0x36..0x38].copy_from_slice(&0x1a0u16.to_le_bytes());
        data[0x1a0..0x1a4].copy_from_slice(&[0x40, 23, 5, 8]);
        data[0x1a6..0x1aa].copy_from_slice(
            &(if kind == 4 {
                0x12345678u32
            } else {
                0x4edcbdcbu32
            })
            .to_le_bytes(),
        );
        if kind == 6 {
            data[..2].copy_from_slice(&0x1234u16.to_le_bytes());
        }
        data[511] = 0u8
            .wrapping_sub(data[..511].iter().fold(0u8, |s, b| s.wrapping_add(*b)))
            .wrapping_add(u8::from(kind == 3));
        data
    }
    #[test]
    fn original_acpi_assembly_bytes_diagnostics_chunking_and_ownership_match() {
        for (index, c) in ACPI_CASES.iter().enumerate() {
            let [kind, fault, reuse, small, reset] = c.spec;
            let mut data = vec![0; 0x100000];
            let bytes = image(if kind >= 11 { 2 } else { kind });
            data[..512].copy_from_slice(&bytes);
            if kind >= 11 {
                let mut first = image(2);
                first[0x55] = 0;
                first[511] =
                    0u8.wrapping_sub(first[..511].iter().fold(0u8, |s, b| s.wrapping_add(*b)));
                data[..512].copy_from_slice(&first);
                data[512..1024].copy_from_slice(&image(2));
            }
            let mut source = Source {
                data,
                fault: if kind == 12 { 129 } else { fault as usize },
                reads: Vec::new(),
            };
            let mut declared = if small != 0 { 512 } else { CAPACITY };
            let mut output = Some(vec![0x6d; declared]);
            if reuse != 0 {
                output.as_mut().unwrap()[..512].copy_from_slice(&image(2));
            }
            let mut memory = Memory {
                requests: Vec::new(),
                freed: 0,
            };
            let mut diagnostics = [0; 88];
            diagnostics[0] = 0x34;
            let status = acquire(
                &mut memory,
                &mut output,
                &mut declared,
                (reuse != 0).then_some(512),
                0x1db510de,
                false,
                &mut diagnostics,
                &mut source,
                &mut time::session(reset != 0),
                &mut time::NoClockPolicy { reset: reset != 0 },
            )
            .unwrap();
            assert_eq!(status.0, c.status, "case{index} {:?}", c.spec);
            assert_eq!(declared, c.declared, "case{index}");
            assert_eq!(
                digest(&output.as_ref().unwrap()[..declared]),
                c.digest,
                "case{index}"
            );
            assert_eq!(diagnostics, c.diagnostics, "case{index}");
            assert_eq!(source.reads.len() / 8, c.read_count, "case{index}");
            assert_eq!(digest(&source.reads), c.read_digest, "case{index}");
            assert_eq!(memory.requests, c.requests, "case{index}");
            assert_eq!(memory.freed, c.freed, "case{index}");
            assert_eq!(memory.requests.len() > 1, c.out_changed, "case{index}");
        }
    }

    struct SplitBuffer {
        read: Vec<u8>,
        write: Vec<u8>,
    }
    impl AsRef<[u8]> for SplitBuffer {
        fn as_ref(&self) -> &[u8] {
            &self.read
        }
    }
    impl AsMut<[u8]> for SplitBuffer {
        fn as_mut(&mut self) -> &mut [u8] {
            &mut self.write
        }
    }
    struct MismatchedStorage {
        write_len: usize,
        requests: Vec<usize>,
        freed: usize,
    }
    impl Storage for MismatchedStorage {
        type Buffer = SplitBuffer;
        fn allocate(&mut self, size: usize) -> Result<SplitBuffer, NvStatus> {
            self.requests.push(size);
            Ok(SplitBuffer {
                read: vec![0; size],
                write: vec![0; self.write_len],
            })
        }
        fn free(&mut self, _: SplitBuffer) {
            self.freed += 1;
        }
    }

    #[test]
    fn allocation_rejects_mismatched_mutable_view_and_frees_once() {
        for write_len in [511usize, 513] {
            let mut storage = MismatchedStorage {
                write_len,
                requests: Vec::new(),
                freed: 0,
            };
            assert_eq!(allocation(&mut storage, 512).err(), Some(Error::Storage));
            assert_eq!(storage.requests, [512]);
            assert_eq!(storage.freed, 1);

            let mut storage = MismatchedStorage {
                write_len,
                requests: Vec::new(),
                freed: 0,
            };
            let mut output = Some(SplitBuffer {
                read: vec![0xaa; 512],
                write: vec![0xaa; 512],
            });
            let mut declared = 256;
            let mut diagnostics = [0; 88];
            let mut source = Source {
                data: Vec::new(),
                fault: 0,
                reads: Vec::new(),
            };
            let err = acquire(
                &mut storage,
                &mut output,
                &mut declared,
                Some(512),
                0x1db510de,
                false,
                &mut diagnostics,
                &mut source,
                &mut time::session(false),
                &mut time::NoClockPolicy { reset: false },
            )
            .unwrap_err();
            assert_eq!(err, Error::Storage);
            assert_eq!(storage.requests, [512]);
            assert_eq!(storage.freed, 1);
            assert_eq!(declared, 256);
            assert_eq!(output.as_ref().unwrap().as_ref(), &[0xaa; 512]);
        }
    }
}
