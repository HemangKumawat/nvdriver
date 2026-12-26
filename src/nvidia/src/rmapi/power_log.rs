//! The GV100 board-power samples returned by 0x2080a60b.

use crate::le::idx::{put_u32, put_u64, zero};
use crate::rmapi::status;
use nv_rs_abi::NvStatus;

const RECORDS: usize = 120;
const RECORD_BYTES: usize = 16;
const HEADER_BYTES: usize = 8;

/// The existing tick's board power readings, in PTIMER order (stock divergence SD-282).
pub struct PowerLog {
    times_ns: [u64; RECORDS],
    power_mw: [u32; RECORDS],
    place: usize,
    used: usize,
}

impl PowerLog {
    pub const EMPTY: Self = Self {
        times_ns: [0; RECORDS],
        power_mw: [0; RECORDS],
        place: 0,
        used: 0,
    };

    pub fn clear(&mut self) {
        self.place = 0;
        self.used = 0;
    }

    pub fn note(&mut self, time_ns: u64, power_mw: u32) {
        self.times_ns[self.place] = time_ns;
        self.power_mw[self.place] = power_mw;
        self.place = (self.place + 1) % RECORDS;
        self.used = (self.used + 1).min(RECORDS);
    }

    /// Copies the ring in place order and reports the byte position of the next record.
    pub fn reply(&self, params: &mut [u8]) -> NvStatus {
        if params.len() != HEADER_BYTES + RECORDS * RECORD_BYTES {
            return status::INVALID_PARAM_STRUCT;
        }
        zero(&mut params[4..]);
        put_u32(params, 4, (self.place * RECORD_BYTES) as u32);
        for i in 0..self.used {
            let at = HEADER_BYTES + i * RECORD_BYTES;
            put_u64(params, at, self.times_ns[i]);
            put_u32(params, at + 8, 1);
            put_u32(params, at + 12, self.power_mw[i]);
        }
        status::OK
    }
}
