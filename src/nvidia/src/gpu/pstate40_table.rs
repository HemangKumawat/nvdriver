//! Read-only parser of the VBIOS P-state Table **4.0** (version byte `0x40`, Maxwell), the
//! table that BIT `'P'` version 2 data dword 0 points at.
//!
//! Layout source: static REA of the 580.178.04 `_nv000258rm` / `_nv000301rm` and the raw-row
//! reader at `.text@0x27dc10`, as recorded in the P-state 4.0 REA report. Evidence tags used
//! below: `[D]` static REA (address + bytes), `[O]` observed bytes, `[A]` analysis, not
//! proven. No hardware run backs this module.
//!
//! The parser is pure and has no caller. It returns raw fields only:
//!
//! - The clock **domain** is the raw sub-entry index. Domain codes and names are not decoded:
//!   the driver holds no name strings, and the index-to-code table (`_nv000177rm`, keyed by
//!   the header's table type) is not used here. A caller that maps index 3 to the memory clock
//!   does so on `[A]` evidence only (the GTX 850M values 405/800/900 MHz fit GDDR5); that
//!   mapping is **unverified**.
//! - Header and entry fields that stock's 4.0 branch never reads are not decoded.
//! - Header sizes other than `0x21` are refused: stock picks a different format string per
//!   size and only `0x21` is verified.
//! - Header byte 6 with bits 4..6 equal to 2 is refused: stock branches to an error there
//!   (`0x280e88`) `[D]`.
//! - Bounds are this module's own: a table that is not wholly inside the image is refused.

use crate::le::get;

/// Version byte stock's dispatcher (`cmp al,0x40`) routes to the 4.0 branch `[D]`.
const VERSION: u8 = 0x40;
/// The only header size the REA verified (`7b1d1b3w1b2d4b1w`) `[D]`.
const HEADER_SIZE: u8 = 0x21;
/// Header byte 6 with bits 4..6 equal to 2 takes stock's error branch (`0x280e88`) `[D]`;
/// the verified 850M slice has byte 6 `0x80`.
const BYTE6_ERROR_BITS: u8 = 0x20;
/// Base entry fields read at byte 2..4 (minimum-voltage word) need at least this much.
const MIN_BASE_SIZE: u8 = 4;
/// A sub-entry holds a 16-bit MHz/mode word first.
const MIN_SUB_SIZE: u8 = 2;
/// The domain presence mask is 16 bits wide `[D]`.
const MASK_BITS: u8 = 16;
/// Sub-entry mode 3 is the "not supported" error path (`0x2813f0`) `[D]`.
const MODE_UNSUPPORTED: u8 = 3;

/// Header of a P-state Table 4.0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PState40Header {
    /// Byte 2: size of the base part of an entry.
    pub base_size: u8,
    /// Byte 3: size of one domain sub-entry.
    pub sub_size: u8,
    /// Byte 4: sub-entries per entry.
    pub sub_count: u8,
    /// Byte 5: number of entries.
    pub entry_count: u8,
    /// Low byte of header dword at 7: selects stock's domain-index-to-code row `[D]`. The rows
    /// are not decoded here.
    pub table_type: u8,
    /// Bits 8..24 of the header dword at 7: bit `i` set means sub-entry `i` is present `[D]`.
    pub domain_mask: u16,
    /// Bytes per entry: `base_size + sub_size * sub_count`.
    pub entry_size: usize,
}

/// Minimum-voltage request of an entry, from the base word at entry byte 2 `[D]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MinVoltRequest {
    /// Word bit 11 clear: a 10-bit index looked up by stock (`_nv060650rm`, `0x281490`).
    Type1 { index: u16 },
    /// Word bit 11 set: the low byte is a voltage-map entry; bit 14 is a separate flag
    /// (`0x280e48..0x280e79`). The entry's meaning in mV is not derived.
    Type2 { entry: u8, flag14: bool },
}

/// Fields decoded from the base part of one entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PState40Entry {
    /// Byte 0, raw. Stock derives P-state `0xf - id` from it; `0xff` and `0x10` are special.
    pub pstate_id: u8,
    /// Minimum-voltage request (word at byte 2).
    pub min_volt: MinVoltRequest,
    /// Word at byte 2, bits 12..14: selector of the second voltage request (read from the
    /// entry word at byte 14 in stock). Raw; the second request is not decoded.
    pub second_request_selector: u8,
}

/// One clock sub-entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PState40Clock {
    /// Raw sub-entry index (0-based). No name or code is attached.
    pub domain: u8,
    /// Bits 0..14 of the sub-entry word.
    pub mhz: u16,
    /// Bits 14..16 of the sub-entry word: 0 base, 1 and 2 as stock's flags; never 3 here.
    pub mode: u8,
}

/// Parses the header of the table at `table` in `rom`.
///
/// `None` for a version other than `0x40`, a header size other than `0x21`, header byte 6
/// with bits 4..6 equal to 2 (stock's error path `[D]`), a base entry smaller than 4 bytes, a
/// sub-entry smaller than 2 bytes, no entries, or a table (header plus all entries) that is
/// not wholly inside `rom`.
pub fn pstate40_header(rom: &[u8], table: usize) -> Option<PState40Header> {
    let head: [u8; HEADER_SIZE as usize] = get::array(rom, table)?;
    let [version, header_size, base_size, sub_size, sub_count, entry_count] =
        [head[0], head[1], head[2], head[3], head[4], head[5]];
    if version != VERSION
        || header_size != HEADER_SIZE
        || (head[6] & 0x70) == BYTE6_ERROR_BITS
        || base_size < MIN_BASE_SIZE
        || sub_size < MIN_SUB_SIZE
        || entry_count == 0
    {
        return None;
    }
    let d7 = crate::le::idx::u32(&head, 7);
    let entry_size = usize::from(base_size)
        .checked_add(usize::from(sub_size).checked_mul(usize::from(sub_count))?)?;
    let end = table
        .checked_add(usize::from(header_size))?
        .checked_add(entry_size.checked_mul(usize::from(entry_count))?)?;
    if end > rom.len() {
        return None;
    }
    Some(PState40Header {
        base_size,
        sub_size,
        sub_count,
        entry_count,
        table_type: (d7 & 0xff) as u8,
        domain_mask: ((d7 >> 8) & 0xffff) as u16,
        entry_size,
    })
}

/// Offset of entry `index`, or `None` past the declared count.
fn entry_offset(table: usize, header: &PState40Header, index: u8) -> Option<usize> {
    if index >= header.entry_count {
        return None;
    }
    table
        .checked_add(usize::from(HEADER_SIZE))?
        .checked_add(header.entry_size.checked_mul(usize::from(index))?)
}

/// Decodes the base part of entry `index`. `None` past the declared count or outside `rom`.
pub fn pstate40_entry(
    rom: &[u8],
    table: usize,
    header: &PState40Header,
    index: u8,
) -> Option<PState40Entry> {
    let at = entry_offset(table, header, index)?;
    let pstate_id = *rom.get(at)?;
    let word = get::u16(rom, at.checked_add(2)?)?;
    let min_volt = if word & 0x0800 != 0 {
        MinVoltRequest::Type2 {
            entry: (word & 0xff) as u8,
            flag14: word & 0x4000 != 0,
        }
    } else {
        MinVoltRequest::Type1 {
            index: word & 0x3ff,
        }
    };
    Some(PState40Entry {
        pstate_id,
        min_volt,
        second_request_selector: ((word >> 12) & 3) as u8,
    })
}

/// Decodes sub-entry `domain` of entry `index`.
///
/// `None` when the entry or domain is out of range, the domain bit is not set in the header
/// mask (stock skips it, `0x280fd2`), the sub-entry is outside `rom`, or its mode is 3
/// (stock's "not supported" error path).
pub fn pstate40_clock(
    rom: &[u8],
    table: usize,
    header: &PState40Header,
    index: u8,
    domain: u8,
) -> Option<PState40Clock> {
    if domain >= header.sub_count
        || domain >= MASK_BITS
        || header.domain_mask & (1u16 << domain) == 0
    {
        return None;
    }
    let at = entry_offset(table, header, index)?
        .checked_add(usize::from(header.base_size))?
        .checked_add(usize::from(header.sub_size).checked_mul(usize::from(domain))?)?;
    let word = get::u16(rom, at)?;
    let mode = (word >> 14) as u8;
    if mode == MODE_UNSUPPORTED {
        return None;
    }
    Some(PState40Clock {
        domain,
        mhz: word & 0x3fff,
        mode,
    })
}

#[cfg(test)]
#[path = "pstate40_table_tests.rs"]
mod tests;
