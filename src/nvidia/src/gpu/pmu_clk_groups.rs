//! GV100 UNIT_CLK wire formats from the 580.178.04 RM and Falcon, verified
//! against the NVD-450 reference encoder and NVD-445 super-surface captures.

use crate::le::{get, idx, set};

use super::gv100_pmu_tables::{contiguous_count, pmu_rom_offset};
use super::pmu_pmgr::write_boardobjgrp_e32_header;
use super::pmu_surface_size::GV100_SUPER_SURFACE_BYTES;
use super::rom_bit::{self, BitClockPtrs};

pub const UNIT_CLK: u8 = 0x0d;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ClkGroup {
    Domain = 0x01,
    Prog = 0x02,
    Adc = 0x03,
    Nafll = 0x04,
    VfPoint = 0x05,
    FreqController = 0x06,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClkWindow {
    pub offset: usize,
    pub header: usize,
    pub entry: usize,
    pub len: usize,
}

impl ClkWindow {
    const fn new(offset: usize, header: usize, entry: usize, len: usize) -> Self {
        assert!(len >= header && (len - header).is_multiple_of(entry));
        assert!((offset + len) as u64 <= GV100_SUPER_SURFACE_BYTES);
        Self {
            offset,
            header,
            entry,
            len,
        }
    }
}

const DOMAIN_SET: ClkWindow = ClkWindow::new(0x079d30, 0x70, 0x190, 0x3270);
const PROG_SET: ClkWindow = ClkWindow::new(0x07f3f0, 0x30, 0xb0, 0xaf80);
const ADC_SET: ClkWindow = ClkWindow::new(0x079500, 0x30, 0x40, 0x0830);
const NAFLL_SET: ClkWindow = ClkWindow::new(0x07ebc0, 0x30, 0x40, 0x0830);
const VF_SET: ClkWindow = ClkWindow::new(0x08a370, 0x110, 0x20, 0x10110);
const FC_SET: ClkWindow = ClkWindow::new(0x07cfa0, 0x20, 0xe0, 0x1c20);

impl ClkGroup {
    pub const fn set_window(self) -> ClkWindow {
        match self {
            Self::Domain => DOMAIN_SET,
            Self::Prog => PROG_SET,
            Self::Adc => ADC_SET,
            Self::Nafll => NAFLL_SET,
            Self::VfPoint => VF_SET,
            Self::FreqController => FC_SET,
        }
    }
}

const DOMAIN_META: [(u8, u32, bool); 10] = [
    (0x01, 0x000001, true),  // GPC
    (0x02, 0x000002, true),  // XBAR
    (0x05, 0x000010, false), // MCLK
    (0x03, 0x000004, true),  // SYS
    (0x04, 0x000008, false), // HUB
    (0x14, 0x100000, true),  // NVD
    (0x13, 0x080000, false), // PWR
    (0x07, 0x000040, false), // DISP
    (0x1a, 0x200000, false), // HOST
    (0x06, 0x000020, false), // PCIEGEN
];

pub const ADC_COUNT: usize = 7;
const NAFLL_COUNT: usize = 9;
const GPC_VF_POINTS: usize = 128;
const VF_PROGRAM_COUNT: usize = 5;
const VF_PROGRAM_DOMAINS: [usize; VF_PROGRAM_COUNT] = [0, 2, 7, 7, 7]; // GPC, MCLK, DISP
const VF_COUNT: usize = GPC_VF_POINTS + VF_PROGRAM_COUNT - 1;
const LUT_MIN_UV: u32 = 450_000;
const LUT_STEP_UV: u32 = 6_250;

const DOMAIN_COUNT: u8 = DOMAIN_META.len() as u8;
const PROG_COUNT: u8 = 23;
const PROG_SLAVE_COUNT: usize = 4;
const PROG_SLAVE_BYTES: usize = 3;
const PROG_BASE_BYTES: usize = 13;
const PROG_VF_OFFSET: usize = PROG_BASE_BYTES + PROG_SLAVE_COUNT * PROG_SLAVE_BYTES;

// CLK_DOMAIN and CLK_PROG encode valid kinds with a zero type byte.
// ADC, NAFLL and FC use zero-type rows only as trailing padding.
struct Table<'a>(&'a [u8]);

impl<'a> Table<'a> {
    fn parse(bytes: &'a [u8], shape: [u8; 2], count: usize, padded: bool) -> Option<Self> {
        let [header, base_entry] = shape.map(usize::from);
        let stride = Self::stride(base_entry);
        if !idx::eq(bytes.get(..3)?, &[0x10, shape[0], shape[1]]) {
            return None;
        }
        let raw_count = usize::from(*bytes.get(3)?);
        let rows = bytes.get(header..header + stride * raw_count)?;
        let active = if padded {
            contiguous_count(raw_count, |i| Some(rows[i * stride]))?
        } else {
            raw_count
        };
        if active != count {
            return None;
        }
        // CLK_PROG appends four slave records and one VF record to each base entry.
        if base_entry != stride && !idx::eq(&bytes[4..header], &[3, 4, 2, 1]) {
            return None;
        }
        Some(Self(&bytes[..header + stride * count]))
    }

    fn header(&self) -> &'a [u8] {
        &self.0[..usize::from(self.0[1])]
    }

    fn rows(&self) -> core::slice::ChunksExact<'a, u8> {
        self.0[self.header().len()..].chunks_exact(Self::stride(self.0[2] as usize))
    }

    fn stride(entry: usize) -> usize {
        // Only CLK_PROG has the 13-byte base entry and appended slave/VF records.
        if entry == PROG_BASE_BYTES {
            PROG_VF_OFFSET + 2
        } else {
            entry
        }
    }

    fn row(&self, index: usize) -> &'a [u8] {
        self.rows().nth(index).unwrap()
    }
}

/// Validated, borrowed GV100 v0x10 clock tables referenced by BIT 'C' v2.
pub struct ClkTables<'a> {
    domains: Table<'a>,
    progs: Table<'a>,
    naflls: Table<'a>,
    adcs: Table<'a>,
    controllers: Table<'a>,
    vf_programs: [u8; VF_PROGRAM_COUNT],
}

impl<'a> ClkTables<'a> {
    /// Table pointers above the legacy image length (`base`) are adjusted by `expansion`.
    pub fn parse(rom: &'a [u8], bit: u32, base: u32, expansion: u32) -> Option<Self> {
        let BitClockPtrs::V2 {
            clocks_table_ptr,
            clock_programming_ptr,
            nafll_table_ptr,
            adc_table_ptr,
            freq_controller_table_ptr,
            ..
        } = rom_bit::parse_last_bit_clock_v2_ptrs(rom, bit)?
        else {
            return None;
        };
        let table = |ptr, shape, count, padded| {
            if ptr == 0 {
                return None;
            }
            let start = pmu_rom_offset(rom.len(), ptr, base, expansion)?;
            Table::parse(&rom[start..], shape, count, padded)
        };
        let mut tables = Self {
            domains: table(clocks_table_ptr, [7, 9], DOMAIN_META.len(), false)?,
            progs: table(clock_programming_ptr, [8, 13], PROG_COUNT as usize, false)?,
            naflls: table(nafll_table_ptr, [6, 15], NAFLL_COUNT, true)?,
            adcs: table(adc_table_ptr, [9, 3], ADC_COUNT, true)?,
            controllers: table(freq_controller_table_ptr, [7, 42], NAFLL_COUNT, true)?,
            vf_programs: [0; VF_PROGRAM_COUNT],
        };
        tables.validate()?;
        tables.validate_naflls()?;
        tables.validate_controllers()?;
        tables.vf_programs = tables.vf_program_ids()?;
        Some(tables)
    }

    fn validate(&self) -> Option<()> {
        for domain in self.domains.rows() {
            match domain[0] {
                0 => continue,
                1 | 2 if domain[1] <= domain[2] && domain[2] < PROG_COUNT => {}
                _ => return None,
            }
            if domain[0] == 2
                && (domain[3] >= DOMAIN_COUNT || self.domains.row(domain[3] as usize)[0] != 1)
            {
                return None;
            }
        }
        for row in self.progs.rows() {
            let kind = row[0] & 0xf;
            if kind > 2
                || prog_source(row) > 2
                || (kind < 2 && prog_slaves(row).any(|s| s[0] >= DOMAIN_COUNT && s[0] != 0xff))
            {
                return None;
            }
        }
        (self.adcs.header()[4] >> 4 == 1
            && self.adcs.rows().all(|row| row[0] == 2)
            && valid_adc_ids(self.adcs.rows().map(|row| row[2])))
        .then_some(())
    }

    // Keep the independent validators in separate frames in the kernel build.
    #[inline(never)]
    fn validate_naflls(&self) -> Option<()> {
        // GV100's nine physical AVFS NAFLLs in the stock VBIOS tables.
        const GV100_AVFS_NAFLL_IDS: u16 = 0x05fd;
        if hardware_id_mask(self.naflls.rows().map(|row| row[2])) != GV100_AVFS_NAFLL_IDS {
            return None;
        }
        let mut gpc = false;
        for nafll in self.naflls.rows() {
            gpc |= nafll[1] == 0;
            if nafll[0] != 1
                || nafll[1] >= DOMAIN_COUNT
                || nafll[3] & 3 == 2
                || usize::from(nafll[5]) >= ADC_COUNT
                || nafll[6] != 0xff
                || nafll[7] & 0x1f == 0
                || (usize::from(nafll[10]) >= NAFLL_COUNT && nafll[10] != 0xff)
                || get::u16(nafll, 11)? == 0
                || get::u16(nafll, 13)? == 0
            {
                return None;
            }
        }
        gpc.then_some(())
    }

    #[inline(never)]
    fn validate_controllers(&self) -> Option<()> {
        if get::u16(self.controllers.header(), 4)? == 0 {
            return None;
        }
        for fc in self.controllers.rows() {
            if fc[0] != 1
                || fc[1] >= DOMAIN_COUNT
                || fc[2] > 0x11
                || get::u16(fc, 28)? as i16 > get::u16(fc, 26)? as i16
                || (get::u16(fc, 30)? as i16) < 0
                || get::u16(fc, 32)? as i16 > 0
                || get::u32(fc, 18)? as i32 > get::u32(fc, 22)? as i32
            {
                return None;
            }
        }
        Some(())
    }

    /// Encodes one SET window. ADC requires seven (hardware ID, offset, gain)
    /// tuples. Invalid calibration and short buffers leave the output untouched.
    pub fn encode_set(
        &self,
        group: ClkGroup,
        out: &mut [u8],
        adc_calibration: Option<&[(u8, i8, i8); ADC_COUNT]>,
    ) -> Option<()> {
        let out = out.get_mut(..group.set_window().len)?;
        let calibration = if group == ClkGroup::Adc {
            let pairs = adc_calibration?;
            if !valid_adc_ids(pairs.iter().map(|pair| pair.0))
                || pairs.iter().any(|&(_, off, gain)| {
                    !(-64..=63).contains(&off) || !(-16..=15).contains(&gain)
                })
            {
                return None;
            }
            Some(pairs)
        } else {
            None
        };
        idx::zero(out);
        match group {
            ClkGroup::Domain => self.encode_domains(out),
            ClkGroup::Prog => self.encode_progs(out),
            ClkGroup::Adc => self.encode_adcs(out, calibration?),
            ClkGroup::Nafll => self.encode_naflls(out),
            ClkGroup::VfPoint => self.encode_vf_points(out),
            ClkGroup::FreqController => self.encode_controllers(out),
        }
        Some(())
    }

    /// The program that the VBIOS names for the GPC domain.
    pub fn gpc_program(&self) -> usize {
        usize::from(self.vf_programs[0])
    }

    fn vf_program_ids(&self) -> Option<[u8; VF_PROGRAM_COUNT]> {
        let mut ids = [0; VF_PROGRAM_COUNT];
        let mut seen = 0u32;
        let mut count = 0;
        for (domain, row) in self
            .domains
            .rows()
            .enumerate()
            .filter(|(_, row)| row[0] == 1)
        {
            for id in row[1]..=row[2] {
                let prog = self.progs.row(usize::from(id));
                if prog[0] & 0xf == 2
                    || seen & (1 << id) != 0
                    || (prog_source(prog) == 2) != (count == 0)
                    || VF_PROGRAM_DOMAINS.get(count) != Some(&domain)
                    || get::u16(prog, 1)? == 0
                {
                    return None;
                }
                *ids.get_mut(count)? = id;
                seen |= 1 << id;
                count += 1;
            }
        }
        (count == ids.len()).then_some(ids)
    }

    fn encode_domains(&self, out: &mut [u8]) {
        let mut prog_mask = 0;
        let mut slave_masks = [0u32; DOMAIN_COUNT as usize];
        for (i, row) in self.domains.rows().enumerate() {
            if row[0] != 0 {
                prog_mask |= 1 << i;
            }
            if row[0] == 2 {
                slave_masks[row[3] as usize] |= 1 << i;
            }
        }
        write_clk_header(out, ClkGroup::Domain, 1, 0xff, DOMAIN_COUNT);
        set::u32(out, 0x0c, prog_mask);
        idx::copy(&mut out[0x14..0x16], &self.domains.header()[5..7]);
        set::u16(out, 0x1a, 0xffff);
        out[0x1c] = 0x31;
        out[0x1f] = 1;
        out[0x20] = 1;
        out[0x24] = 1;
        idx::copy(
            &mut out[0x50..0x60],
            &[
                0, 2, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
            ],
        );
        for (i, row) in self.domains.rows().enumerate() {
            let entry = clk_entry(out, DOMAIN_SET, i);
            let (which, api, nafll) = DOMAIN_META[i];
            entry[0] = [3, 5, 6][row[0] as usize];
            set::u32(entry, 4, u32::from(which));
            set::u32(entry, 8, api);
            if row[0] == 0 {
                entry[0x0c] = u8::from(i == 9);
                idx::copy(&mut entry[0x14..0x16], &row[3..5]);
                continue;
            }
            entry[0x0c] = u8::from(nafll);
            entry[0x0d] = if nafll {
                1
            } else if i == 2 {
                0
            } else {
                2
            };
            entry[0x18] = 1;
            idx::copy(&mut entry[0x1c..0x1e], &row[1..3]);
            entry[0x1e] = if nafll { row[8] & 1 } else { 0 };
            entry[0x54] = row[7] & 0xf;
            entry[0x55] = if nafll { row[7] >> 4 } else { 0xff };
            if row[0] == 1 {
                idx::copy(&mut entry[0x28..0x2c], &row[3..7]);
                set::u32(entry, 0x5c, slave_masks[i]);
            } else {
                entry[0x59] = row[3];
            }
        }
    }

    fn encode_progs(&self, out: &mut [u8]) {
        write_clk_header(out, ClkGroup::Prog, 2, 0xff, PROG_COUNT);
        out[0x28] = PROG_SLAVE_COUNT as u8;
        out[0x29] = 1;
        for (i, row) in self.progs.rows().enumerate() {
            let entry = clk_entry(out, PROG_SET, i);
            let kind = row[0] & 0xf;
            let source = prog_source(row);
            entry[0] = [3, 4, 1][kind as usize];
            entry[6] = source;
            idx::copy(&mut entry[8..10], &row[1..3]);
            if source == 0 {
                entry[0x0a] = row[3];
            }
            if kind == 2 {
                continue;
            }
            entry[0x0d] = row[0] >> 7;
            entry[0x0e] = row[PROG_VF_OFFSET];
            set::u32(entry, 0x10, u32::MAX);
            for (slave, bios) in prog_slaves(row).enumerate() {
                if kind == 0 {
                    let offset = 0x5d + slave * 2;
                    idx::copy(&mut entry[offset..offset + 2], &bios[..2]);
                } else {
                    let offset = 0x5e + slave * 4;
                    entry[offset] = bios[0];
                    set::u16(entry, offset + 2, get::u16(bios, 1).unwrap() & 0x3fff);
                }
            }
            // Zero-filled here; on captured GV100 starts, stock `_nv052695rm` copies in
            // `_nv020771rm` (`0x1a87e2..0x1a87f4`) and `_nv020773rm` (`0x1abe43..0x1abe56`)
            // differ at pad offsets `+0x0f`, `+0x63`, `+0x67`, and on some boards `+0x5f`.
        }
        let mut first = 0;
        for (i, &program) in self.vf_programs.iter().enumerate() {
            let entry = clk_entry(out, PROG_SET, usize::from(program));
            let end = first + if i == 0 { GPC_VF_POINTS } else { 1 };
            set::u16(entry, 0x10, first as u16);
            set::u16(entry, 0x12, (end - 1) as u16);
            first = end;
        }
    }

    fn encode_adcs(&self, out: &mut [u8], calibration: &[(u8, i8, i8); ADC_COUNT]) {
        let mut shared = [0u32; ADC_COUNT];
        for row in self.naflls.rows() {
            shared[row[5] as usize] |= 1 << row[2];
        }
        let mask = write_clk_header(out, ClkGroup::Adc, 1, 3, ADC_COUNT as u8);
        out[0x0c] = 1; // CLK_ADC_DEVICES_VERSION_10
        out[0x0d] = (self.adcs.header()[4] >> 3) & 1;
        set::u32(out, 0x10, mask);
        for (i, row) in self.adcs.rows().enumerate() {
            let entry = clk_entry(out, ADC_SET, i);
            let &(_, offset, gain) = calibration.iter().find(|pair| pair.0 == row[2]).unwrap();
            entry[0] = row[0];
            entry[4] = row[2];
            entry[7] = 1;
            set::u32(entry, 8, shared[i]);
            entry[0x15] = 1;
            entry[0x18] = offset as u8;
            entry[0x19] = gain as u8;
            entry[0x1c] = 0xff;
        }
    }

    fn encode_naflls(&self, out: &mut [u8]) {
        let mut domain_masks = [0u32; DOMAIN_META.len()];
        for (i, row) in self.naflls.rows().enumerate() {
            domain_masks[row[1] as usize] |= 1 << i;
        }
        // RM _nv014140rm elects the lowest BOARDOBJ slot in each domain.
        let gpc_mask = domain_masks[0];
        #[allow(clippy::manual_isolate_lowest_one)] // Keep the stock low-bit expression.
        let gpc_leader = gpc_mask & gpc_mask.wrapping_neg();
        let primary = domain_masks[1..]
            .iter()
            .fold(gpc_leader, |mask, &slots| mask | slots.isolate_lowest_one());
        let mask = write_clk_header(out, ClkGroup::Nafll, 1, 1, NAFLL_COUNT as u8);
        let non_gpc = mask ^ gpc_mask;
        set::u32(out, 0x0c, primary);
        set::u32(out, 0x10, LUT_STEP_UV);
        set::u32(out, 0x14, LUT_MIN_UV);
        out[0x18] = GPC_VF_POINTS as u8;
        set::u32(out, 0x1c, mask);
        set::u32(out, 0x20, non_gpc);
        for (i, row) in self.naflls.rows().enumerate() {
            let entry = clk_entry(out, NAFLL_SET, i);
            entry[0] = row[0];
            entry[4] = row[2];
            entry[5] = row[7] & 0x1f;
            idx::copy(&mut entry[6..8], &row[5..7]);
            idx::copy(&mut entry[0x0a..0x0c], &row[11..13]);
            set::u16(entry, 0x0c, 1);
            set::u32(entry, 0x10, DOMAIN_META[row[1] as usize].1);
            entry[0x14] = row[3] & 3;
            set::u16(entry, 0x16, u16::from((row[3] >> 2) & 0xf));
            entry[0x1c] = 1;
            idx::copy(&mut entry[0x1e..0x20], &row[13..15]);
            let dvco_vfe_idx = if row[9] == 0xff {
                u16::MAX
            } else {
                u16::from(row[9])
            };
            set::u16(entry, 0x20, dvco_vfe_idx);
            entry[0x22] = row[10];
            entry[0x23] = (row[7] >> 5) & 1;
            entry[0x24] = 1;
            let broadcast = if primary & (1 << i) != 0 {
                domain_masks[row[1] as usize]
            } else {
                0
            };
            set::u32(entry, 0x28, broadcast);
        }
    }

    fn encode_vf_points(&self, out: &mut [u8]) {
        write_clk_header(out, ClkGroup::VfPoint, 5, 0xff, VF_COUNT as u8);
        for i in 0..GPC_VF_POINTS {
            let entry = clk_entry(out, VF_SET, i);
            entry[0] = 3;
            set::u32(entry, 8, LUT_MIN_UV + i as u32 * LUT_STEP_UV);
        }
        for (i, &program) in self.vf_programs[1..].iter().enumerate() {
            let entry = clk_entry(out, VF_SET, GPC_VF_POINTS + i);
            entry[0] = 2;
            idx::copy(
                &mut entry[6..8],
                &self.progs.row(usize::from(program))[1..3],
            );
        }
    }

    fn encode_controllers(&self, out: &mut [u8]) {
        write_clk_header(out, ClkGroup::FreqController, 1, 0xff, NAFLL_COUNT as u8);
        set::u32(
            out,
            0x0c,
            u32::from(get::u16(self.controllers.header(), 4).unwrap()),
        );
        out[0x11] = self.controllers.header()[6] & 1;
        for (i, row) in self.controllers.rows().enumerate() {
            let entry = clk_entry(out, FC_SET, i);
            entry[0] = row[0];
            entry[5] = row[2];
            entry[6] = row[3] & 3;
            // bDisable at +0x07 starts clear. Falcon 0x2682c reads slowdown at +0x38.
            set::u32(entry, 8, DOMAIN_META[row[1] as usize].1);
            idx::copy(&mut entry[0x0c..0x14], &row[26..34]);
            idx::copy(&mut entry[0x24..0x38], &row[6..26]);
            entry[0x38] = row[4];
            entry[0x39] = row[5] & 1;
            entry[0x3a] = row[38];
            idx::copy(&mut entry[0x3c..0x3e], &row[39..41]);
            entry[0x3e] = row[34];
            idx::copy(&mut entry[0x40..0x42], &row[35..37]);
        }
    }
}

fn prog_source(row: &[u8]) -> u8 {
    (row[0] >> 4) & 7
}

fn write_clk_header(out: &mut [u8], group: ClkGroup, kind: u8, tag: u8, count: u8) -> u32 {
    let mask = u32::MAX >> (32 - count.min(32));
    write_boardobjgrp_e32_header(out, group as u8, count, mask);
    // E255 and E512 share the prefix and extend the E32 object mask.
    out[0] = kind;
    out[1] = tag;
    for offset in (32..usize::from(count)).step_by(8) {
        out[8 + offset / 8] = u8::MAX >> (8 - (usize::from(count) - offset).min(8));
    }
    mask
}

fn clk_entry(out: &mut [u8], window: ClkWindow, index: usize) -> &mut [u8] {
    let offset = window.header + index * window.entry;
    &mut out[offset..offset + window.entry]
}

fn prog_slaves(row: &[u8]) -> core::slice::Iter<'_, [u8; PROG_SLAVE_BYTES]> {
    row[PROG_BASE_BYTES..PROG_VF_OFFSET].as_chunks().0.iter()
}

// Both the VBIOS table and the calibration array contain exactly seven entries.
fn valid_adc_ids(ids: impl Iterator<Item = u8>) -> bool {
    const GV100_ADC_IDS: u16 = 0x1f9; // SHARED (0) and GPC0..5 (3..=8)
    hardware_id_mask(ids) == GV100_ADC_IDS
}

// Callers compare against a mask with exactly as many set bits as input rows,
// so an out-of-range or repeated ID always leaves a required bit clear.
fn hardware_id_mask(ids: impl Iterator<Item = u8>) -> u16 {
    ids.fold(0u16, |mask, id| {
        mask | 1u16.checked_shl(u32::from(id)).unwrap_or(0)
    })
}

#[cfg(test)]
#[path = "pmu_clk_groups_tests.rs"]
pub(super) mod tests;
