//! GV100 monolithic BIF power-policy callback _nv017282 -> _nv017281.
//! This is one callback inside StateLoad, not complete StateLoad or GPU boot.
//! Inputs name original object offsets where semantic names are unproved.
use super::super::registers::RegisterIo;
use nv_rs_abi::NvStatus;

/// Required snapshot of already initialized GPU/platform software fields.
/// There is deliberately no Default: an unknown platform is not all-false.
pub struct PowerInputs {
    pub gpu_94c: bool,
    pub gpu_940: bool,
    pub gpu_91a: bool,
    pub gpu_541b: bool,
    pub gpu_541c: bool,
    pub gpu_541e: bool,
    pub gpu_5420: bool,
    /// Fields in the object at global RM +0x208.
    pub platform_62: bool,
    pub platform_63: bool,
    pub platform_66: bool,
    /// Field in the global RM object itself, not the +0x208 object.
    pub system_6f: bool,
}
/// Mutable fields published at the same points as the original callback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerState {
    pub bif_954: bool,
    pub bif_955: bool,
    pub bif_959: bool,
    pub bif_95a: bool,
    pub bif_a34: bool,
    pub bif_a38: u32,
    pub gpu_2068_33f: bool,
    pub gpu_20e0_14e: bool,
}
/// VBIOS device identification and FUSE services used by GV100 callbacks.
/// Implementations must use the original initialized providers, not invent
/// policy values when those providers or a platform field are unavailable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FusePolicy {
    Value(u32),
    /// An actually executed provider returned this failure.
    ProviderFailure(NvStatus),
}
pub trait PowerIo: RegisterIo {
    /// _nv060058: read the initialized VBIOS device identifier.
    fn vbios_device_id(&mut self) -> Result<u16, NvStatus>;
    /// OBJFUSE provider +0x118. Outer Err means unavailable/backend failure
    /// and stops; ProviderFailure means an executed original provider failure.
    fn fuse_policy(&mut self, key: u32) -> Result<FusePolicy, NvStatus>;
    /// OBJFUSE provider +0x130, arguments (0x57c,1,0). Outer Err stops;
    /// Ok(status) is the actual executed provider status (original ignores it).
    fn fuse_write_57c(&mut self) -> Result<NvStatus, NvStatus>;
}
fn change<B: RegisterIo>(io: &mut B, offset: u32, clear: u32, set: u32) -> Result<(), NvStatus> {
    let old = io.read32(offset)?;
    let new = (old & !clear) | set;
    if old != new {
        io.write32(offset, new)?;
    }
    Ok(())
}
/// Execute the verified complete _nv017282/_nv017281 callback and its three
/// selected GV100 children. Requires serialized, owned GV100 BAR0, initialized
/// BIF/VBIOS/OS state and a known recovery owner before any write is attempted.
///
/// Original FUSE-policy failures are intentionally consumed: +0x618 disables
/// mode B, and +0x628 skips its FUSE write. Register errors from the checked
/// Rust backend stop further operations; prior writes/state remain in effect.
/// No rollback is invented for these device power transitions. There are no
/// polls, delays or timeout loops in these original selected callbacks.
pub fn apply_power_policy<B: PowerIo>(
    io: &mut B,
    inputs: &PowerInputs,
    state: &mut PowerState,
) -> Result<(), NvStatus> {
    // _nv017282 always writes even if bit 4 was already clear.
    let initial = io.read32(0x8c300)?;
    io.write32(0x8c300, initial & !0x10)?;

    let link_type = if inputs.gpu_541e {
        3
    } else if inputs.gpu_541c {
        2
    } else {
        u32::from(inputs.gpu_541b)
    };
    let special = !inputs.gpu_94c && (link_type == 3 || link_type == 1 || inputs.gpu_5420);
    let initial = io.read32(0x88610)?;
    let mut mode_a = initial & 1 != 0;
    let mut mode_b = initial & (1 << 12) != 0;
    if state.bif_a34 {
        match state.bif_a38 & 3 {
            1 => mode_a = true,
            2 => mode_a = false,
            _ => {}
        }
        match (state.bif_a38 >> 2) & 3 {
            1 => mode_b = true,
            2 => mode_b = false,
            _ => {}
        }
        if state.bif_a38 & 0x80000000 != 0 {
            state.gpu_2068_33f = false;
            state.gpu_20e0_14e = false;
        }
    } else {
        let id = io.vbios_device_id()?;
        if inputs.platform_66 && inputs.gpu_940 && !inputs.gpu_91a {
            mode_b = false;
        } else if special {
            if (0x13ba..=0x13bc).contains(&id) || (!inputs.gpu_91a && inputs.system_6f) {
                mode_b = false;
            }
        } else if inputs.platform_62 && !inputs.platform_63 && !inputs.gpu_940 {
            mode_b = false;
        }
    }
    if state.bif_959 || state.bif_95a {
        mode_a = false;
    }
    // _nv017821: success iff query succeeded and returned zero.
    if io.fuse_policy(0xff00001f)? != FusePolicy::Value(0) {
        mode_b = false;
    }
    let cap = (io.read32(0x8c1c0)? >> 20) & 15;
    match cap {
        0 => {}
        1 => mode_b = false,
        _ => {
            mode_a = false;
            mode_b = false;
        }
    }
    let enable = mode_a || mode_b;
    state.bif_954 = mode_a;
    state.bif_955 = mode_b;
    // _nv017776: query even when enabled; failed query means no FUSE write.
    if let FusePolicy::Value(policy) = io.fuse_policy(0xff000023)? {
        if policy != 1 && !enable {
            let _ = io.fuse_write_57c()?;
        }
    }
    change(io, 0x2241c, 0x81, if enable { 0x81 } else { 0 })?;
    let old = io.read32(0x8841c)?;
    if mode_b {
        io.write32(0x8841c, old & 0xbfffdfff)?;
        change(io, 0x880a8, 15, 3)?;
        change(io, 0x8c1c0, 0xf0000, 0x30000)?;
        change(io, 0x8c2c0, 0x800001, 0)?;
        // +0x2f8 = _nv017786; this is a second distinct read/conditional write.
        change(io, 0x8c2c0, 0x700000, 0)?;
    } else {
        if enable {
            io.write32(0x8841c, (old & 0xffffdfff) | 0xc0000000)?;
            change(io, 0x880a8, 15, 2)?;
            change(io, 0x8c1c0, 0xf0000, 0x20000)?;
        } else {
            io.write32(0x8841c, old | 0xc0006000)?;
            change(io, 0x8c1c0, 0xf0000, 0x10000)?;
        }
        change(io, 0x8c2c0, 0, 0x800000)?;
    }
    // Original always writes this last register, even when already equal.
    let initial = io.read32(0x8c040)?;
    let speed = (io.read32(0x88088)? >> 16) & 15;
    let value = (initial & 0xfff3ffff)
        | match speed {
            1 => 0x80000,
            2 => 0x40000,
            _ => 0,
        };
    io.write32(0x8c040, value)
}

/// Selected direct FUSE provider route only: _nv029006 -> _nv029045 ->
/// _nv029047. Other provider/interception routes must be selected beforehand.
/// GPU+0x4de4 suppresses these two offsets, returning zero without MMIO.
pub fn read_fuse_policy_physical<B: RegisterIo>(
    io: &mut B,
    gpu_4de4: bool,
    key: u32,
) -> Result<u32, NvStatus> {
    let offset = match key {
        0xff00001f => 0x21250,
        0xff000023 => 0x2157c,
        _ => return Err(NvStatus::NOT_SUPPORTED),
    };
    if gpu_4de4 {
        return Ok(0);
    }
    Ok(io.read32(offset)? & 1)
}
/// Exact selected _nv029061 direct route: write value1 to FUSE offset0x57c,
/// translated by _nv029047 to BAR0+0x2157c. The original provider
/// routing/power guard is required; this is never executed speculatively.
pub fn write_fuse_57c_physical<B: RegisterIo>(io: &mut B, gpu_4de4: bool) -> Result<(), NvStatus> {
    if gpu_4de4 {
        return Ok(());
    }
    io.write32(0x2157c, 1)
}

impl PowerInputs {
    /// Decode the exact original580 software-object layout from bounded trusted
    /// snapshots. This does not infer these fields from PCI device IDs and does
    /// not follow raw pointers. Short/unknown snapshots are rejected.
    pub fn decode_original_layout(
        gpu: &[u8],
        platform_208: &[u8],
        system: &[u8],
    ) -> Result<Self, NvStatus> {
        fn bit(bytes: &[u8], offset: usize) -> Result<bool, NvStatus> {
            bytes
                .get(offset)
                .map(|b| *b != 0)
                .ok_or(NvStatus::INVALID_ARGUMENT)
        }
        Ok(Self {
            gpu_94c: bit(gpu, 0x94c)?,
            gpu_940: bit(gpu, 0x940)?,
            gpu_91a: bit(gpu, 0x91a)?,
            gpu_541b: bit(gpu, 0x541b)?,
            gpu_541c: bit(gpu, 0x541c)?,
            gpu_541e: bit(gpu, 0x541e)?,
            gpu_5420: bit(gpu, 0x5420)?,
            platform_62: bit(platform_208, 0x62)?,
            platform_63: bit(platform_208, 0x63)?,
            platform_66: bit(platform_208, 0x66)?,
            system_6f: bit(system, 0x6f)?,
        })
    }
}
impl PowerState {
    pub fn decode_original_layout(
        bif: &[u8],
        engine_2068: &[u8],
        engine_20e0: &[u8],
    ) -> Result<Self, NvStatus> {
        fn bit(bytes: &[u8], offset: usize) -> Result<bool, NvStatus> {
            bytes
                .get(offset)
                .map(|b| *b != 0)
                .ok_or(NvStatus::INVALID_ARGUMENT)
        }
        let control = crate::le::get::u32(bif, 0xa38).ok_or(NvStatus::INVALID_ARGUMENT)?;
        Ok(Self {
            bif_954: bit(bif, 0x954)?,
            bif_955: bit(bif, 0x955)?,
            bif_959: bit(bif, 0x959)?,
            bif_95a: bit(bif, 0x95a)?,
            bif_a34: bit(bif, 0xa34)?,
            bif_a38: control,
            gpu_2068_33f: bit(engine_2068, 0x33f)?,
            gpu_20e0_14e: bit(engine_20e0, 0x14e)?,
        })
    }
}
/// Original _nv060058 performs two little-endian word reads: ROM+0x18 gives
/// the PCIR header offset, then header+6 gives the device identifier. This helper
/// reads an already validated initialized VBIOS image, not PCI or MMIO directly.
pub fn device_id_from_validated_rom(rom: &[u8]) -> Result<u16, NvStatus> {
    fn word(bytes: &[u8], offset: usize) -> Result<u16, NvStatus> {
        crate::le::get::u16(bytes, offset).ok_or(NvStatus::INVALID_ARGUMENT)
    }
    let pcir = usize::from(word(rom, 0x18)?);
    word(rom, pcir + 6)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::collections::BTreeMap;
    use std::vec::Vec;
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Event {
        Read(u32),
        Write(u32, u32),
        DeviceId,
        Policy(u32),
        FuseWrite,
    }
    struct Io {
        regs: BTreeMap<u32, u32>,
        trace: Vec<Event>,
        device_id: u16,
        policy_1f: Result<u32, NvStatus>,
        policy_23: Result<u32, NvStatus>,
        reg_calls: usize,
        fail_reg: Option<usize>,
        provider_unavailable: bool,
    }
    impl Io {
        fn new(a: bool, b: bool) -> Self {
            Self {
                regs: BTreeMap::from([
                    (0x8c300, 0x10),
                    (0x88610, u32::from(a) | (u32::from(b) << 12)),
                    (0x2241c, 0),
                    (0x8841c, 0),
                    (0x880a8, 0),
                    (0x8c1c0, 0),
                    (0x8c2c0, 0),
                    (0x8c040, 0),
                    (0x88088, 1 << 16),
                ]),
                trace: Vec::new(),
                device_id: 0x1234,
                policy_1f: Ok(0),
                policy_23: Ok(0),
                reg_calls: 0,
                fail_reg: None,
                provider_unavailable: false,
            }
        }
        fn reg_status(&mut self) -> Result<(), NvStatus> {
            let n = self.reg_calls;
            self.reg_calls += 1;
            if self.fail_reg == Some(n) {
                Err(NvStatus(0x51))
            } else {
                Ok(())
            }
        }
    }
    impl RegisterIo for Io {
        fn read32(&mut self, o: u32) -> Result<u32, NvStatus> {
            self.trace.push(Event::Read(o));
            self.reg_status()?;
            Ok(self.regs[&o])
        }
        fn write32(&mut self, o: u32, v: u32) -> Result<(), NvStatus> {
            self.trace.push(Event::Write(o, v));
            self.reg_status()?;
            self.regs.insert(o, v);
            Ok(())
        }
    }
    impl PowerIo for Io {
        fn vbios_device_id(&mut self) -> Result<u16, NvStatus> {
            self.trace.push(Event::DeviceId);
            Ok(self.device_id)
        }
        fn fuse_policy(&mut self, key: u32) -> Result<FusePolicy, NvStatus> {
            self.trace.push(Event::Policy(key));
            if self.provider_unavailable {
                return Err(NvStatus::NOT_SUPPORTED);
            }
            Ok(
                match match key {
                    0xff00001f => self.policy_1f,
                    0xff000023 => self.policy_23,
                    _ => panic!("unexpected FUSE query"),
                } {
                    Ok(value) => FusePolicy::Value(value),
                    Err(status) => FusePolicy::ProviderFailure(status),
                },
            )
        }
        fn fuse_write_57c(&mut self) -> Result<NvStatus, NvStatus> {
            self.trace.push(Event::FuseWrite);
            // Original ignores executed provider failure.
            Ok(NvStatus(0xffff))
        }
    }
    fn inputs() -> PowerInputs {
        PowerInputs {
            gpu_94c: false,
            gpu_940: false,
            gpu_91a: false,
            gpu_541b: false,
            gpu_541c: false,
            gpu_541e: false,
            gpu_5420: false,
            platform_62: false,
            platform_63: false,
            platform_66: false,
            system_6f: false,
        }
    }
    fn state() -> PowerState {
        PowerState {
            bif_954: true,
            bif_955: true,
            bif_959: false,
            bif_95a: false,
            bif_a34: false,
            bif_a38: 0,
            gpu_2068_33f: true,
            gpu_20e0_14e: true,
        }
    }
    #[test]
    fn disabled_exact_provider_and_register_order() {
        use Event::*;
        let mut io = Io::new(false, false);
        io.regs.insert(0x2241c, 0x81);
        let mut s = state();
        apply_power_policy(&mut io, &inputs(), &mut s).unwrap();
        assert!(!s.bif_954 && !s.bif_955);
        assert_eq!(
            io.trace,
            [
                Read(0x8c300),
                Write(0x8c300, 0),
                Read(0x88610),
                DeviceId,
                Policy(0xff00001f),
                Read(0x8c1c0),
                Policy(0xff000023),
                FuseWrite,
                Read(0x2241c),
                Write(0x2241c, 0),
                Read(0x8841c),
                Write(0x8841c, 0xc0006000),
                Read(0x8c1c0),
                Write(0x8c1c0, 0x10000),
                Read(0x8c2c0),
                Write(0x8c2c0, 0x800000),
                Read(0x8c040),
                Read(0x88088),
                Write(0x8c040, 0x80000),
            ]
        );
    }
    #[test]
    fn mode_b_has_two_distinct_8c2c0_updates_and_preserves_other_bits() {
        let mut io = Io::new(true, true);
        io.regs.insert(0x8c2c0, 0x80f00001);
        io.regs.insert(0x8841c, u32::MAX);
        let mut s = state();
        apply_power_policy(&mut io, &inputs(), &mut s).unwrap();
        assert!(s.bif_954 && s.bif_955);
        assert_eq!(io.regs[&0x8841c], 0xbfffdfff);
        assert_eq!(io.regs[&0x880a8] & 15, 3);
        assert_eq!(io.regs[&0x8c1c0] & 0xf0000, 0x30000);
        assert_eq!(io.regs[&0x8c2c0], 0x80000000);
        let n = io
            .trace
            .iter()
            .position(|e| *e == Event::Read(0x8c2c0))
            .unwrap();
        assert_eq!(
            &io.trace[n..n + 4],
            &[
                Event::Read(0x8c2c0),
                Event::Write(0x8c2c0, 0x80700000),
                Event::Read(0x8c2c0),
                Event::Write(0x8c2c0, 0x80000000),
            ]
        );
        assert!(!io.trace.contains(&Event::FuseWrite));
    }
    #[test]
    fn mode_a_and_write_elision_do_not_elide_unconditional_writes() {
        let mut io = Io::new(true, false);
        io.regs.insert(0x2241c, 0x81);
        io.regs.insert(0x880a8, 2);
        io.regs.insert(0x8c1c0, 0x20000);
        io.regs.insert(0x8c2c0, 0x800000);
        let mut s = state();
        apply_power_policy(&mut io, &inputs(), &mut s).unwrap();
        assert!(s.bif_954 && !s.bif_955);
        let writes: Vec<_> = io
            .trace
            .iter()
            .filter(|e| matches!(e, Event::Write(..)))
            .copied()
            .collect();
        assert_eq!(
            writes,
            [
                Event::Write(0x8c300, 0),
                Event::Write(0x8841c, 0xc0000000),
                Event::Write(0x8c040, 0x80000)
            ]
        );
    }
    #[test]
    fn fuse_failures_and_capabilities_disable_only_verified_modes() {
        for (cap, policy, expected) in [
            (0, Ok(0), (true, true)),
            (1, Ok(0), (true, false)),
            (2, Ok(0), (false, false)),
            (15, Ok(0), (false, false)),
            (0, Ok(1), (true, false)),
            (0, Err(NvStatus(0xffff)), (true, false)),
        ] {
            let mut io = Io::new(true, true);
            io.regs.insert(0x8c1c0, cap << 20);
            io.policy_1f = policy;
            io.policy_23 = Err(NvStatus(0xffff));
            let mut s = state();
            apply_power_policy(&mut io, &inputs(), &mut s).unwrap();
            assert_eq!((s.bif_954, s.bif_955), expected);
            assert!(!io.trace.contains(&Event::FuseWrite));
        }
    }
    #[test]
    fn override_bypasses_device_id_and_retains_exact_software_side_effects() {
        let mut io = Io::new(false, false);
        let mut s = state();
        s.bif_a34 = true;
        s.bif_a38 = 0x80000005; // explicitly enable both modes.
        apply_power_policy(&mut io, &inputs(), &mut s).unwrap();
        assert!(s.bif_954 && s.bif_955);
        assert!(!s.gpu_2068_33f && !s.gpu_20e0_14e);
        assert!(!io.trace.contains(&Event::DeviceId));
        s.bif_a38 = 0x0a; // explicitly disable both modes.
        apply_power_policy(&mut io, &inputs(), &mut s).unwrap();
        assert!(!s.bif_954 && !s.bif_955);
    }
    #[test]
    fn platform_and_device_id_predicate_boundaries() {
        for (id, special, system, expected) in [
            (0x13b9, true, false, true),
            (0x13ba, true, false, false),
            (0x13bc, true, false, false),
            (0x13bd, true, false, true),
            (0x1234, true, true, false),
            (0x13ba, false, false, true),
        ] {
            let mut io = Io::new(false, true);
            io.device_id = id;
            let mut p = inputs();
            p.gpu_541b = special;
            p.system_6f = system;
            let mut s = state();
            apply_power_policy(&mut io, &p, &mut s).unwrap();
            assert_eq!(s.bif_955, expected);
        }
        for (gpu_940, gpu_91a, p62, p63, p66, expected) in [
            (true, false, false, false, true, false),
            (true, true, false, false, true, true),
            (false, false, true, false, false, false),
            (false, false, true, true, false, true),
        ] {
            let mut io = Io::new(false, true);
            let mut p = inputs();
            let mut s = state();
            p.gpu_940 = gpu_940;
            p.gpu_91a = gpu_91a;
            p.platform_62 = p62;
            p.platform_63 = p63;
            p.platform_66 = p66;
            apply_power_policy(&mut io, &p, &mut s).unwrap();
            assert_eq!(s.bif_955, expected);
        }
    }
    #[test]
    fn link_type_priority_and_bif_disable_flags() {
        for (f94c, f541b, f541c, f541e, f5420, expected) in [
            (false, true, false, false, false, false),
            (false, true, true, false, false, true),
            (false, true, true, true, false, false),
            (false, false, true, false, true, false),
            (true, true, false, false, true, true),
        ] {
            let mut p = inputs();
            let mut s = state();
            let mut io = Io::new(false, true);
            p.gpu_94c = f94c;
            p.gpu_541b = f541b;
            p.gpu_541c = f541c;
            p.gpu_541e = f541e;
            p.gpu_5420 = f5420;
            io.device_id = 0x13ba;
            apply_power_policy(&mut io, &p, &mut s).unwrap();
            assert_eq!(s.bif_955, expected);
        }
        for (f959, f95a) in [(true, false), (false, true), (true, true)] {
            let mut s = state();
            s.bif_959 = f959;
            s.bif_95a = f95a;
            let mut io = Io::new(true, true);
            apply_power_policy(&mut io, &inputs(), &mut s).unwrap();
            assert!(!s.bif_954 && s.bif_955);
        }
    }
    #[test]
    fn final_speed_mapping_preserves_all_unrelated_bits() {
        for (speed, selected) in [(0, 0), (1, 0x80000), (2, 0x40000), (3, 0), (15, 0)] {
            let mut io = Io::new(false, false);
            io.regs.insert(0x8c040, u32::MAX);
            io.regs.insert(0x88088, speed << 16);
            apply_power_policy(&mut io, &inputs(), &mut state()).unwrap();
            assert_eq!(io.regs[&0x8c040], 0xfff3ffff | selected);
        }
    }
    #[test]
    fn every_register_failure_stops_without_followup_or_false_success() {
        for (a, b) in [(true, true), (true, false), (false, false)] {
            let mut baseline = Io::new(a, b);
            apply_power_policy(&mut baseline, &inputs(), &mut state()).unwrap();
            for fail in 0..baseline.reg_calls {
                let mut io = Io::new(a, b);
                io.fail_reg = Some(fail);
                assert_eq!(
                    apply_power_policy(&mut io, &inputs(), &mut state()),
                    Err(NvStatus(0x51))
                );
                assert_eq!(io.reg_calls, fail + 1);
                assert!(matches!(
                    io.trace.last(),
                    Some(Event::Read(_) | Event::Write(..))
                ));
            }
        }
    }
    #[test]
    fn physical_fuse_provider_mapping_mask_and_suppression() {
        let mut io = Io::new(false, false);
        io.regs.insert(0x21250, 0xfffffffe);
        io.regs.insert(0x2157c, u32::MAX);
        assert_eq!(read_fuse_policy_physical(&mut io, false, 0xff00001f), Ok(0));
        assert_eq!(read_fuse_policy_physical(&mut io, false, 0xff000023), Ok(1));
        write_fuse_57c_physical(&mut io, false).unwrap();
        assert_eq!(io.regs[&0x2157c], 1);
        let n = io.trace.len();
        assert_eq!(read_fuse_policy_physical(&mut io, true, 0xff00001f), Ok(0));
        write_fuse_57c_physical(&mut io, true).unwrap();
        assert_eq!(
            read_fuse_policy_physical(&mut io, false, 123),
            Err(NvStatus::NOT_SUPPORTED)
        );
        assert_eq!(io.trace.len(), n);
    }
    #[test]
    fn bounded_original_layout_and_option_rom_device_id_decoding() {
        let mut gpu = std::vec![0;0x5421];
        gpu[0x541e] = 2;
        gpu[0x940] = 1;
        let mut platform = [0; 0x67];
        platform[0x66] = 1;
        let mut global = [0; 0x70];
        global[0x6f] = 1;
        let p = PowerInputs::decode_original_layout(&gpu, &platform, &global).unwrap();
        assert!(p.gpu_541e && p.gpu_940 && p.platform_66 && p.system_6f);
        assert!(PowerInputs::decode_original_layout(&gpu[..0x5420], &platform, &global).is_err());
        assert!(PowerState::decode_original_layout(&[0; 0xa3b], &[0; 0x340], &[0; 0x14f]).is_err());
        let mut rom = [0; 0x50];
        rom[0x18] = 0x30;
        rom[0x36] = 0xba;
        rom[0x37] = 0x13;
        assert_eq!(device_id_from_validated_rom(&rom), Ok(0x13ba));
        rom[0x19] = 1;
        assert!(device_id_from_validated_rom(&rom).is_err());
        assert!(device_id_from_validated_rom(&rom[..0x19]).is_err());
    }
    #[test]
    fn unavailable_fuse_backend_does_not_become_consumed_provider_failure() {
        let mut io = Io::new(true, true);
        io.provider_unavailable = true;
        assert_eq!(
            apply_power_policy(&mut io, &inputs(), &mut state()),
            Err(NvStatus::NOT_SUPPORTED)
        );
        assert_eq!(io.trace.last(), Some(&Event::Policy(0xff00001f)));
        assert!(!io
            .trace
            .iter()
            .any(|e| matches!(e, Event::Write(0x2241c, ..))));
    }
}
