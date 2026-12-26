//! Byte-reader based DCB 4.x header and DCB 4.1 GPIO assignment table parsing.
use super::rom_dcb::{dcb40_42_layout_len, DcbGpioEntry as RomGpioEntry, DCB_SIGNATURE};

/// Decoded 5-byte DCB 4.1 GPIO Assignment Table entry (`_nv059910rm` `0x2b6e48..0x2b6eb4`,
/// `_nv030016rm` active-low check).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DcbGpioEntry {
    pub pin: u8,
    pub skip: bool,
    pub func: u8,
    pub out_hw_enum: u8,
    pub input_mux: u8,
    pub off_enable: u8,
    pub on_enable: u8,
    /// `true` when `on_data == 0` (`_nv030016rm` `gpioIsActiveLow`).
    pub active_low: bool,
}

/// Decodes the five-byte prefix used by the GPIO lookup.
#[must_use]
pub const fn decode_dcb41_gpio_entry(word0: u32, byte4: u8) -> DcbGpioEntry {
    let (entry, skip) = RomGpioEntry::unpack_v41(word0, byte4 as u16);
    DcbGpioEntry {
        pin: entry.pin,
        skip,
        func: entry.function,
        out_hw_enum: entry.mode,
        input_mux: ((word0 >> 24) & 0x1f) as u8,
        off_enable: entry.off_enable,
        on_enable: entry.on_enable,
        active_low: entry.on_data == 0,
    }
}

fn read_u16_with(rd_u8: &mut impl FnMut(usize) -> Option<u8>, off: usize) -> Option<u16> {
    let low = u16::from(rd_u8(off)?);
    let high = u16::from(rd_u8(off.checked_add(1)?)?);
    Some(low | (high << 8))
}

fn read_u32_with(rd_u8: &mut impl FnMut(usize) -> Option<u8>, off: usize) -> Option<u32> {
    let low = u32::from(read_u16_with(rd_u8, off)?);
    let high = u32::from(read_u16_with(rd_u8, off.checked_add(2)?)?);
    Some(low | (high << 16))
}

/// Returns the offset and declared length of the parent DCB 4.0–4.2 header.
/// A zero pointer is absent. An invalid header or failed read returns `None`.
/// The backing only needs to cover the fixed layout selected by `_nv000066rm`.
pub(crate) fn find_dcb4x_header_with(
    len: usize,
    rd_u8: &mut impl FnMut(usize) -> Option<u8>,
) -> Option<Option<(usize, usize)>> {
    if len < 0x38 {
        return None;
    }
    let dcb = usize::from(read_u16_with(rd_u8, 0x36)?);
    if dcb == 0 {
        return Some(None);
    }
    if len.checked_sub(dcb)? < 2 || !(0x40..=0x42).contains(&rd_u8(dcb)?) {
        return None;
    }
    let declared_len = usize::from(rd_u8(dcb + 1)?);
    if dcb + dcb40_42_layout_len(declared_len)? > len
        || read_u32_with(rd_u8, dcb + 6)? != DCB_SIGNATURE
    {
        return None;
    }
    Some(Some((dcb, declared_len)))
}

/// Locates the GPIO assignment table pointer at DCB + 0x0a.
/// `Some(None)` means the DCB or GPIO pointer is zero. `None` means an invalid
/// header, an out-of-bounds pointer, or a failed read.
pub fn find_dcb41_gpio_table_with(
    len: usize,
    rd_u8: &mut impl FnMut(usize) -> Option<u8>,
) -> Option<Option<usize>> {
    let Some((dcb, _)) = find_dcb4x_header_with(len, rd_u8)? else {
        return Some(None);
    };
    let gpio = usize::from(read_u16_with(rd_u8, dcb + 0x0a)?);
    (gpio < len).then_some((gpio != 0).then_some(gpio))
}

/// Stock `580.178.04` `_nv059995rm` table 0 (`.data+0x3d380`, 254 entries): maps raw DCB 4.x
/// GPIO function bytes (`0x00..=0xfd`) to RM logical GPIO function IDs (`0` = unmapped).
/// Preserves stock alias pairs such as `0x09` / `0x7b` -> `0x0a` (`FAN_PWM`), `0x41` / `0x44`
/// -> `0x4a`, `0x35` / `0x4d` -> `0x7a`, and `0x73` / `0x77` -> `0x93`.
pub const DCB_GPIO_FUNC_TO_LOGICAL: [u8; 254] = [
    0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10,
    0x11, 0x12, 0x13, 0x00, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x00, 0x1d, 0x00, 0x00, 0x20,
    0x21, 0x22, 0x23, 0x24, 0x3e, 0x36, 0x00, 0x28, 0x29, 0x2a, 0x2b, 0x2c, 0x2d, 0x2e, 0x3f, 0x40,
    0x8d, 0x42, 0x00, 0x00, 0x79, 0x7a, 0x38, 0x39, 0xdc, 0xdd, 0xde, 0x00, 0x00, 0x47, 0x48, 0x91,
    0x49, 0x4a, 0x4b, 0x4c, 0x4a, 0x00, 0x00, 0x00, 0x00, 0x4e, 0x4f, 0x50, 0x52, 0x7a, 0x57, 0x58,
    0x54, 0x5a, 0x5b, 0x5c, 0x5d, 0x00, 0x85, 0x86, 0x87, 0x88, 0x5f, 0x60, 0x61, 0x62, 0x64, 0x65,
    0x66, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x63, 0x8a, 0x8b, 0x8c, 0x89,
    0x90, 0x75, 0x00, 0x93, 0x94, 0x95, 0x96, 0x93, 0x92, 0x97, 0x98, 0x0a, 0x9a, 0x7d, 0x7e, 0x7f,
    0x77, 0x78, 0x80, 0x9f, 0x9e, 0xa4, 0xa0, 0xa1, 0x00, 0x00, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa,
    0xab, 0xac, 0xad, 0xae, 0xaf, 0xb0, 0xb1, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba,
    0xbb, 0xbc, 0xbd, 0xbe, 0xbf, 0xc0, 0xc1, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca,
    0xcb, 0xcc, 0xcd, 0xce, 0xd0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xd1, 0xd2, 0xd3, 0xd4, 0xd5,
    0xd6, 0xd7, 0xd8, 0x82, 0x81, 0x00, 0x00, 0x1e, 0x1c, 0xd9, 0xda, 0xdb, 0x00, 0x83, 0x00, 0x8e,
    0x00, 0x45, 0x46, 0x00, 0x00, 0x3a, 0x3b, 0x3c, 0x3d, 0x41, 0x43, 0x00, 0x44, 0x51, 0x14, 0x1f,
    0x27, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x2f, 0x8f, 0x9b,
    0xa2, 0xa3, 0xcf, 0xdf, 0xe0, 0xe1, 0x00, 0x00, 0x00, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6,
];

/// Translates a raw function to its primary-domain RM logical GPIO ID.
#[must_use]
pub const fn dcb_gpio_func_to_logical(raw_func: u8) -> Option<u8> {
    let index = raw_func as usize;
    if index >= DCB_GPIO_FUNC_TO_LOGICAL.len() {
        return None;
    }
    let logical = DCB_GPIO_FUNC_TO_LOGICAL[index];
    if logical == 0 {
        None
    } else {
        Some(logical)
    }
}

/// For these IDs, a skipped row clears the function's pin mask
/// (`_nv059910rm` → `_nv030020rm` / `_nv030008rm`).
const fn dcb_gpio_logical_supports_skip_clear(logical: u8) -> bool {
    matches!(logical, 0x10 | 0x49..=0x4b | 0x90..=0x91 | 0xa4)
}

fn read_dcb41_gpio_row(
    off: usize,
    rd_u8: &mut impl FnMut(usize) -> Option<u8>,
) -> Option<DcbGpioEntry> {
    let word0 = read_u32_with(rd_u8, off)?;
    Some(decode_dcb41_gpio_entry(word0, rd_u8(off + 4)?))
}

/// Resolves an alias through `_nv059995rm` and returns the final descriptor
/// for its lowest registered pin (`_nv029968rm`, `_nv030022rm`).
/// The reader must provide stable bytes across both passes. Failed reads,
/// malformed tables, and unresolved or invalid pins return `None`.
pub fn find_dcb41_gpio_by_func_with(
    gpio_off: usize,
    len: usize,
    target_func: u8,
    rd_u8: &mut impl FnMut(usize) -> Option<u8>,
) -> Option<DcbGpioEntry> {
    let target_logical = dcb_gpio_func_to_logical(target_func)?;
    if len.checked_sub(gpio_off)? < 4 {
        return None;
    }
    let version = rd_u8(gpio_off)?;
    let header_len = usize::from(rd_u8(gpio_off + 1)?);
    let count = usize::from(rd_u8(gpio_off + 2)?);
    let stride = usize::from(rd_u8(gpio_off + 3)?);
    if version != 0x41 || header_len < 6 || stride < 5 || count > 64 {
        return None;
    }
    let first = gpio_off.checked_add(header_len)?;
    if first.checked_add(count * stride)? > len {
        return None;
    }
    let mut target_mask = 0u64;
    for index in 0..count {
        let entry = read_dcb41_gpio_row(first + index * stride, rd_u8)?;
        if dcb_gpio_func_to_logical(entry.func) == Some(target_logical) {
            if entry.skip {
                if dcb_gpio_logical_supports_skip_clear(target_logical) {
                    target_mask = 0;
                }
            } else {
                target_mask |= 1u64 << entry.pin;
            }
        }
    }
    if target_mask == 0 {
        return None;
    }
    let pin = target_mask.trailing_zeros() as u8;

    // Replay registrations only for the selected pin. Its descriptor can be
    // overwritten by a different function, including an unmapped ID (logical 0).
    let mut seen_funcs = [0u64; 4];
    let mut pin_logical = 0xff;
    let mut pin_desc = None;
    for index in 0..count {
        let entry = read_dcb41_gpio_row(first + index * stride, rd_u8)?;
        if entry.func == 0xff {
            continue;
        }
        let logical = dcb_gpio_func_to_logical(entry.func).unwrap_or(0);
        let seen = &mut seen_funcs[usize::from(logical >> 6)];
        let bit = 1u64 << (logical & 63);
        if entry.skip {
            if dcb_gpio_logical_supports_skip_clear(logical) {
                *seen &= !bit;
            }
        } else if entry.pin == pin {
            if (*seen & bit) != 0 && pin_logical != logical {
                // _nv030006rm invalidates a conflicting repeat registration.
                pin_logical = 0xff;
                pin_desc = None;
            } else {
                *seen |= bit;
                pin_logical = logical;
                pin_desc = Some(entry);
            }
        }
    }
    pin_desc
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use std::{vec, vec::Vec};

    const DCB: usize = 0x40;
    const GPIO: usize = 0x3f;

    fn rom(version: u8, declared_len: u8) -> [u8; 100] {
        let mut rom = [0; 100];
        rom[0x36] = DCB as u8;
        rom[DCB..DCB + 2].copy_from_slice(&[version, declared_len]);
        rom[DCB + 6..DCB + 10].copy_from_slice(&[0xcb, 0xbd, 0xdc, 0x4e]);
        rom[DCB + 10] = GPIO as u8;
        rom
    }

    fn locate(rom: &[u8], len: usize) -> Option<Option<usize>> {
        find_dcb41_gpio_table_with(len, &mut |off| rom.get(off).copied())
    }

    #[test]
    fn parent_layouts_and_signature() {
        let lengths = [(24, 23), (25, 25), (34, 27), (35, 35), (255, 35)];
        for version in 0x40..=0x42 {
            for (declared, needed) in lengths {
                let mut rom = rom(version, declared);
                let end = DCB + needed;
                let header = find_dcb4x_header_with(end, &mut |off| rom.get(off).copied());
                assert_eq!(header, Some(Some((DCB, usize::from(declared)))));
                assert_eq!(locate(&rom, end), Some(Some(GPIO)));
                assert_eq!(locate(&rom, end - 1), None);
                rom[DCB + 9] ^= 1;
                assert_eq!(locate(&rom, end), None);
            }
        }
    }

    #[test]
    fn table_locator_distinguishes_absent_invalid_and_unreadable() {
        for (index, value, expected) in [
            (0x36, 0, Some(None)),
            (0x36, 255, None),
            (DCB, 0x43, None),
            (DCB + 1, 22, None),
            (DCB + 10, 0, Some(None)),
            (DCB + 10, 99, Some(Some(99))),
            (DCB + 10, 100, None),
        ] {
            let mut rom = rom(0x41, 35);
            rom[index] = value;
            assert_eq!(locate(&rom, rom.len()), expected);
        }
        let rom = rom(0x41, 35);
        for failed in [0x37, DCB, DCB + 1, DCB + 8, DCB + 11] {
            let mut rd = |off| rom.get(off).copied().filter(|_| off != failed);
            assert_eq!(find_dcb41_gpio_table_with(rom.len(), &mut rd), None);
        }
        assert_eq!(locate(&rom, 0x37), None);
    }

    #[test]
    fn row_fields_and_polarity() {
        for (word, byte, expected) in [
            (0xaa7b_09bf, 0xa0, (63, false, 1, 1, true)),
            (0xaa7b_09c0, 0x40, (0, true, 0, 0, false)),
        ] {
            let row = decode_dcb41_gpio_entry(word, byte);
            assert_eq!((row.func, row.out_hw_enum), (0x09, 0x7b));
            let (pin, skip, off, on, low) = expected;
            assert_eq!((row.pin, row.skip, row.active_low), (pin, skip, low));
            assert_eq!((row.off_enable, row.on_enable), (off, on));
        }
    }

    fn table(rows: &[[u8; 5]]) -> Vec<u8> {
        let mut table = vec![0x41, 6, rows.len() as u8, 5, 0, 0];
        table.extend(rows.iter().flatten().copied());
        table
    }

    fn lookup(rom: &[u8], len: usize, func: u8) -> Option<DcbGpioEntry> {
        find_dcb41_gpio_by_func_with(0, len, func, &mut |off| rom.get(off).copied())
    }

    #[test]
    fn aliases_and_shared_pin_registration() {
        let rows = [
            [20, 0x09, 0, 0, 0x40],
            [5, 0x7b, 0, 0, 0x40],
            [5, 0x09, 0, 0, 0],
            [5, 0xff, 0, 0, 0x40],
            [5, 0x13, 0, 0, 0x40],
            [5, 0x7b, 0, 0, 0],
        ];
        for (count, expected) in [
            (2, Some((5, 0x7b, false))),
            (4, Some((5, 0x09, true))),
            (5, Some((5, 0x13, false))),
            (6, None),
        ] {
            let rom = table(&rows[..count]);
            let result =
                lookup(&rom, rom.len(), 0x09).map(|row| (row.pin, row.func, row.active_low));
            assert_eq!(result, expected);
        }
    }

    #[test]
    fn skipped_rows_clear_only_the_designated_functions() {
        for (func, cleared) in [(0x0f, true), (0x44, true), (0x09, false), (0x3d, false)] {
            let start = [5, func, 0, 0, 0];
            let skip = [0x40, func, 0, 0, 0];
            let rom = table(&[start, skip]);
            let pin = lookup(&rom, rom.len(), func).map(|row| row.pin);
            assert_eq!(pin, (!cleared).then_some(5));
            let rom = table(&[start, skip, [20, func, 0, 0, 0]]);
            let pin = lookup(&rom, rom.len(), func).unwrap().pin;
            assert_eq!(pin, if cleared { 20 } else { 5 });
            let rom = table(&[[5, 0x00, 0, 0, 0], start, skip, [5, 0x01, 0, 0, 0], start]);
            let registered = lookup(&rom, rom.len(), 0x00).map(|row| row.func);
            assert_eq!(registered, cleared.then_some(func));
        }
    }

    #[test]
    fn invalid_truncated_empty_and_failed_reads() {
        let rom = table(&[[63, 0x7b, 0, 0, 0]]);
        assert_eq!(lookup(&rom, rom.len(), 0x09).unwrap().pin, 63);
        for (len, header) in [
            (3, [0x41, 6, 1, 5]),
            (10, [0x41, 6, 1, 5]),
            (11, [0x41, 6, 1, 6]),
            (11, [0x40, 6, 1, 5]),
            (11, [0x41, 5, 1, 5]),
            (11, [0x41, 6, 1, 4]),
            (11, [0x41, 6, 65, 5]),
            (6, [0x41, 6, 0, 5]),
        ] {
            let mut rom = rom.clone();
            rom[..4].copy_from_slice(&header);
            assert_eq!(lookup(&rom, len, 0x09), None);
        }
        for (failed_off, failed_visit) in [(2, 1), (6, 1), (10, 1), (10, 2)] {
            let mut visits = 0;
            let mut rd = |off| {
                visits += usize::from(off == failed_off);
                rom.get(off).copied().filter(|_| visits != failed_visit)
            };
            let result = find_dcb41_gpio_by_func_with(0, rom.len(), 0x09, &mut rd);
            assert_eq!(result, None);
        }
    }
}
