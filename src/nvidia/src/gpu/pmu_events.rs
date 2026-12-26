//! GV100 PMU event messages: classification and the original's dispatch table.
//!
//! A message read from the PMU message queue is a reply when bytes 5 and 6
//! are 0x0f and 0x04; everything else is an event (_nv052433rm).  For an
//! event the original runs two things:
//!
//! * _nv052036rm walks the handler list at PMU+d98 and matches byte 0 (the
//!   unit).  No function of the 580.178.04 object stores a non-null pointer
//!   there (the only stores are the two clears of the ConstructEngine and of
//!   the destructor and the unlink of _nv052037rm), so the list is empty and
//!   the walk does nothing.
//! * _nv052457rm updates the event statistics (_nv052459rm: the timer value
//!   minus the PMU's time stamp at message +0x10) and selects a function by
//!   `byte 5 << 8 | byte 6` from a fixed table of 40 entries.  A pair that is
//!   not in the table is recorded as a diagnostic and dropped.
//!
//! The table was checked by executing the original for 432 pairs.  The
//! functions themselves belong to the PMU's client engines (Lpwr for unit 3,
//! Perf for unit 0x13, ...) and are not reproduced: `Handler` only names
//! them.  One is the PMU class's own: (0x0f, 1) is _nv021459rm, which clears
//! the flag the unload waits on.
use nv_rs_abi::NvStatus;

/// Bytes 5 and 6 of a reply.
pub const REPLY_UNIT: u8 = 0x0f;
pub const REPLY_TYPE: u8 = 4;
/// Offset of the PMU's time stamp in an event.
pub const STAMP_OFFSET: usize = 0x10;
/// The event that ends the unload's wait (_nv021459rm clears PMU+f70).
pub const DETACHED: (u8, u8) = (0x0f, 1);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Handler {
    pub unit: u8,
    pub kind: u8,
    /// Number of the original function: 43072 is _nv043072rm.
    pub function: u32,
}

const fn entry(unit: u8, kind: u8, function: u32) -> Handler {
    Handler {
        unit,
        kind,
        function,
    }
}

/// The table of _nv052457rm, in key order.
pub const HANDLERS: [Handler; 40] = [
    entry(0x03, 0, 43072),
    entry(0x03, 1, 43075),
    entry(0x03, 2, 43073),
    entry(0x03, 3, 43074),
    entry(0x03, 4, 43070),
    entry(0x03, 5, 43071),
    entry(0x03, 6, 43069),
    entry(0x03, 7, 43076),
    entry(0x08, 0, 56653),
    entry(0x09, 0, 29236),
    entry(0x09, 1, 29235),
    entry(0x09, 2, 29234),
    entry(0x0d, 0, 20703),
    entry(0x0d, 1, 20704),
    entry(0x0f, 0, 21461),
    entry(0x0f, 1, 21459),
    entry(0x0f, 2, 21460),
    entry(0x0f, 3, 21463),
    entry(0x0f, 4, 21464),
    entry(0x11, 0, 51095),
    entry(0x11, 1, 51096),
    entry(0x13, 0, 50826),
    entry(0x13, 1, 50835),
    entry(0x13, 2, 50836),
    entry(0x13, 3, 50834),
    entry(0x13, 4, 50831),
    entry(0x13, 5, 50832),
    entry(0x13, 6, 50827),
    entry(0x13, 7, 50833),
    entry(0x13, 8, 50828),
    entry(0x13, 9, 50830),
    entry(0x14, 0, 59137),
    entry(0x14, 1, 59136),
    entry(0x16, 0, 24042),
    entry(0x18, 0, 51625),
    entry(0x18, 1, 51624),
    entry(0x1b, 0, 17675),
    entry(0x1b, 1, 17674),
    entry(0x1b, 2, 17673),
    entry(0x1c, 0, 51084),
];

/// The function _nv052457rm selects for bytes 5 and 6 of a message.
pub fn handler(unit: u8, kind: u8) -> Option<&'static Handler> {
    HANDLERS
        .iter()
        .find(|handler| handler.unit == unit && handler.kind == kind)
}

/// The test of _nv052433rm on a message that was read.
pub fn is_reply(message: &[u8]) -> bool {
    message[5] == REPLY_UNIT && message[6] == REPLY_TYPE
}

/// The four words _nv052459rm keeps (transport +188, +198, +1a0, +1a4).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Statistics {
    pub count: u64,
    pub total: u64,
    pub shortest: u32,
    pub longest: u32,
}

impl Default for Statistics {
    fn default() -> Self {
        Self {
            count: 0,
            total: 0,
            shortest: u32::MAX,
            longest: 0,
        }
    }
}

impl Statistics {
    /// `now` is the timer value read for this event (_nv059599rm).
    pub fn record(&mut self, now: u32, message: &[u8]) {
        let stamp = crate::le::idx::u32(message, STAMP_OFFSET);
        let delay = now.wrapping_sub(stamp);
        self.count = self.count.wrapping_add(1);
        self.total = self.total.wrapping_add(u64::from(delay));
        self.shortest = self.shortest.min(delay);
        self.longest = self.longest.max(delay);
    }
}

/// How many events of each unit and type came, for the log. The PMU can send dozens a second.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Tally {
    total: u32,
    pairs: [(u8, u8, u32); Self::PAIRS],
}

impl Tally {
    /// More than one session has shown. Events of further pairs count in the total only.
    const PAIRS: usize = 16;

    pub const fn new() -> Self {
        Self {
            total: 0,
            pairs: [(0, 0, 0); Self::PAIRS],
        }
    }

    /// Counts one event message. True for the first one of its pair.
    pub fn count(&mut self, message: &[u8]) -> bool {
        self.total = self.total.saturating_add(1);
        let (unit, kind) = (message[5], message[6]);
        for pair in &mut self.pairs {
            if pair.2 == 0 {
                *pair = (unit, kind, 1);
                return true;
            }
            if (pair.0, pair.1) == (unit, kind) {
                pair.2 = pair.2.saturating_add(1);
                return false;
            }
        }
        false
    }

    pub const fn total(&self) -> u32 {
        self.total
    }

    /// Unit, type and number of events, in the order of the first event.
    pub fn pairs(&self) -> impl Iterator<Item = (u8, u8, u32)> + '_ {
        self.pairs.iter().copied().take_while(|pair| pair.2 != 0)
    }
}

impl Default for Tally {
    fn default() -> Self {
        Self::new()
    }
}

/// What _nv052457rm returns: the function's status, or for a pair without a
/// function byte 2 of the message.  The caller ignores it.
pub fn result(handler: Option<&Handler>, status: NvStatus, message: &[u8]) -> u32 {
    match handler {
        Some(_) => status.0,
        None => u32::from(message[2]),
    }
}

#[cfg(test)]
#[path = "pmu_events_tests.rs"]
mod tests;
