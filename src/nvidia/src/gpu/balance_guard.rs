//! Fault rules for GV100 PMU power input balancing (`PMGR LOAD`).
//! Pure state machine (no register/kernel access); callers pass readings, VBIOS limits, and ms.
//! Stock 580.178.04 PMU (`listing.asm` `0x143e0..0x1454b`, `0x16dfc`) drives balance PWM (`0xe118`,
//! period 540 in `0xe114`) with no input-0 stop and waits when its 15-entry MSGQ fills (`0x0db1..0x0df5`).

use super::gv100_p0_boost::{MAX_SAFE_GPC_NDIV, MIN_SAFE_GPC_NDIV};

pub const PWM_PERIOD: u32 = 540;
pub const MSGQ_FULL: u32 = 15;
/// Below this total (mW), share/duty/repeat checks are skipped: idle cards draw 29..35%.
const LOADED_MW: u32 = 100_000;
const MIN_GPC_NDIV: u32 = MIN_SAFE_GPC_NDIV as u32;
const MAX_GPC_NDIV: u32 = MAX_SAFE_GPC_NDIV as u32;

/// Card limits from the VBIOS power policy table (`_nv013040rm`) and active runtime settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub input0_rated_mw: u32,
    pub input0_max_mw: u32,
    pub other_rated_mw: u32,
    pub total_mw: u32,
    pub max_rail_mv: u32,
    pub max_celsius: u32,
}

/// One tick's observation while balancing is active. Powers in mW (0 = no reading).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub total_mw: u32,
    pub input0_mw: u32,
    pub duty: u32,
    pub period: u32,
    pub rail_mv: u32,
    pub ndiv: u32,
    pub asked_ndiv: u32,
    pub celsius: u32,
    pub messages: u32,
    pub failed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Fault {
    Missing = 1,
    Input0Rated = 2,
    Input0Max = 3,
    Total = 4,
    Share = 5,
    Rising = 6,
    Repeated = 7,
    Pwm = 8,
    Silent = 9,
    Rail = 10,
    Clock = 11,
    Hot = 12,
    Messages = 13,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub fault: Option<Fault>,
    /// True once when full duty with low input-0 share has lasted 1 s (no fault; log once).
    pub full_duty_low_share: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Guard {
    total_mw: u32,
    input0_mw: u32,
    duty: u32,
    clock_ceiling: u32,
    read_ms: u64,
    input0_rated_ms: u64,
    total_ms: u64,
    share_ms: u64,
    rise_ms: u64,
    full_ms: u64,
    same_ms: u64,
    clock_drop_ms: u64,
    input0_max_high: bool,
    full_logged: bool,
}

/// Exact integer share comparison against `r0 / (r0 + other) + pm / 1000` (pm may be negative).
fn share_cmp(i0: u32, tot: u32, r0: u32, other: u32, pm: i32) -> core::cmp::Ordering {
    let (rs, t) = (u128::from(r0) + u128::from(other), u128::from(tot));
    let (lhs, base) = (1000 * u128::from(i0) * rs, 1000 * t * u128::from(r0));
    let d = u128::from(pm.unsigned_abs()) * t * rs;
    if rs == 0 {
        return core::cmp::Ordering::Equal;
    }
    if pm >= 0 {
        lhs.cmp(&(base + d))
    } else {
        (lhs + d).cmp(&base)
    }
}

impl Guard {
    /// Evaluates one observation at monotonic time `now_ms` against `limits`.
    pub fn check(&mut self, look: Look, limits: &Limits, now_ms: u64) -> Outcome {
        let stamp = now_ms.saturating_add(1);
        let last = *self;
        let run = |w, on, keep| u64::from(on) * if w != 0 && keep { w } else { stamp };
        let since = |w: u64, ok: bool| run(w, ok, true);
        let lasts = |s: u64, ms: u64| s != 0 && stamp.saturating_sub(s) >= ms;
        let read = look.total_mw != 0 && look.input0_mw != 0;
        let loaded = read && look.total_mw >= LOADED_MW;
        let (r0, other) = (limits.input0_rated_mw, limits.other_rated_mw);
        if read || self.read_ms == 0 {
            self.read_ms = stamp;
        }
        let over_max = look.input0_mw > limits.input0_max_mw;
        let two_over_max = over_max && last.input0_max_high;
        if look.input0_mw != 0 {
            self.input0_max_high = over_max;
            self.input0_rated_ms = since(last.input0_rated_ms, look.input0_mw > r0);
        }
        if look.total_mw != 0 {
            self.total_ms = since(last.total_ms, look.total_mw > limits.total_mw);
        }
        let sh = |pm: i32| share_cmp(look.input0_mw, look.total_mw, r0, other, pm);
        self.share_ms = since(last.share_ms, loaded && sh(26).is_gt());
        let rising = loaded && sh(10).is_gt();
        self.rise_ms = run(last.rise_ms, rising, look.duty > last.duty);
        let pwm_ok = look.period == PWM_PERIOD && look.duty <= PWM_PERIOD;
        let full = loaded && pwm_ok && look.duty == PWM_PERIOD && sh(-10).is_lt();
        self.full_ms = since(last.full_ms, full);
        let full_duty_low_share = !self.full_logged && lasts(self.full_ms, 1_000);
        self.full_logged |= full_duty_low_share;
        let same = look.total_mw == last.total_mw && look.input0_mw == last.input0_mw;
        self.same_ms = run(last.same_ms, loaded, same);
        (self.total_mw, self.input0_mw, self.duty) = (look.total_mw, look.input0_mw, look.duty);
        let ok_ndiv = |n| (MIN_GPC_NDIV..=MAX_GPC_NDIV).contains(&n);
        let (asked_ok, ndiv_ok) = (ok_ndiv(look.asked_ndiv), ok_ndiv(look.ndiv));
        if asked_ok {
            let snap = self.clock_ceiling == 0
                || look.asked_ndiv >= self.clock_ceiling
                || (ndiv_ok && look.ndiv <= look.asked_ndiv);
            self.clock_drop_ms = since(self.clock_drop_ms, !snap);
            if snap || lasts(self.clock_drop_ms, 1_000) {
                (self.clock_ceiling, self.clock_drop_ms) = (look.asked_ndiv, 0);
            }
        }
        let clock_bad = !asked_ok || !ndiv_ok || look.ndiv > self.clock_ceiling;
        let fault = match () {
            () if !pwm_ok => Some(Fault::Pwm),
            () if look.failed => Some(Fault::Silent),
            () if lasts(self.read_ms, 500) => Some(Fault::Missing),
            () if two_over_max => Some(Fault::Input0Max),
            () if lasts(self.input0_rated_ms, 2_000) => Some(Fault::Input0Rated),
            () if lasts(self.total_ms, 2_000) => Some(Fault::Total),
            () if look.rail_mv > limits.max_rail_mv => Some(Fault::Rail),
            () if clock_bad => Some(Fault::Clock),
            () if look.celsius >= limits.max_celsius => Some(Fault::Hot),
            () if look.messages >= MSGQ_FULL => Some(Fault::Messages),
            () if lasts(self.share_ms, 400) => Some(Fault::Share),
            () if lasts(self.rise_ms, 400) => Some(Fault::Rising),
            () if lasts(self.same_ms, 2_001) => Some(Fault::Repeated),
            () => None,
        };
        Outcome {
            fault,
            full_duty_low_share,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Fault::*, *};
    const Q: Limits = Limits {
        input0_rated_mw: 66_000,
        input0_max_mw: 78_000,
        other_rated_mw: 175_000,
        total_mw: 250_000,
        max_rail_mv: 760,
        max_celsius: 75,
    };
    fn lk(t: u32, i0: u32, d: u32) -> Look {
        let mut l = Look::default();
        (l.total_mw, l.input0_mw, l.duty, l.period) = (t, i0, d, PWM_PERIOD);
        (l.rail_mv, l.ndiv, l.asked_ndiv, l.celsius, l.messages) = (750, 126, 126, 50, 3);
        l
    }
    fn first(e: u64, lim: &Limits, it: impl IntoIterator<Item = Look>) -> Option<(u64, Fault)> {
        let mut g = Guard::default();
        it.into_iter()
            .zip(0..)
            .find_map(|(l, i)| g.check(l, lim, i * e).fault.map(|f| (i * e, f)))
    }
    #[test]
    fn fault_rules_and_limits() {
        let ok = lk(180_000, 49_300, 490);
        let clk = |mut l: Look, a, n| {
            (l.asked_ndiv, l.ndiv) = (a, n);
            l
        };
        for e in [50u64, 200] {
            let dn = (0..18).map(|i| lk(45_400, 14_000, 270 - 15 * i));
            let up = (0..12).map(|i| {
                let n = 142 + (i % 2) * (4 + i);
                clk(lk(180_000 + i, 49_300 + 20 * i, 480 + 5 * i), 158, n)
            });
            let hd =
                (0..80).map(|i| clk(lk(226_000 + i % 3, 61_900, 520 + 20 * (i % 2)), 158, 158));
            assert_eq!(first(e, &Q, dn.chain(up).chain(hd)), None);
            assert_eq!(first(e, &Q, (0..60).map(|i| lk(99_999, 38_000, i))), None);
        }
        let f0 = |l| first(50, &Q, [l]);
        let pair = |a: fn(&mut Look), b: fn(&mut Look), f: Fault| {
            let (mut x, mut y) = (ok, ok);
            a(&mut x);
            b(&mut y);
            assert_eq!([f0(x), f0(y)], [None, Some((0, f))]);
        };
        pair(|l| l.rail_mv = 760, |l| l.rail_mv = 761, Rail);
        pair(|l| l.celsius = 74, |l| l.celsius = 75, Hot);
        pair(|l| l.messages = 14, |l| l.messages = 15, Messages);
        pair(|_| {}, |l| l.failed = true, Silent);
        pair(|l| l.duty = 540, |l| l.duty = 541, Pwm);
        pair(|_| {}, |l| l.period = 0, Pwm);
        pair(|_| {}, |l| (l.duty, l.period) = (u32::MAX, u32::MAX), Pwm);
        let v = |i: u32, t, i0, d| lk(t + i % 2, i0, d);
        for e in [50u64, 200] {
            let af = |ms: u64| ms.div_ceil(e) * e;
            let c = |n: u32, f: &dyn Fn(u32) -> Look, w| assert_eq!(first(e, &Q, (0..n).map(f)), w);
            let i0 = |i, w| v(i, 225_000, w, 500);
            c(2, &|i| i0(i, 78_001), Some((e, Input0Max)));
            c(3, &|i| i0(i, if i == 1 { 50_000 } else { 78_001 }), None);
            let m0 = |i| i0(i, if i == 1 { 0 } else { 78_001 });
            c(3, &m0, Some((2 * e, Input0Max)));
            c(60, &|i| i0(i, 66_001), Some((2_000, Input0Rated)));
            c(60, &|i| i0(i, 66_000), None);
            let b = |i| i0(i, if i == 5 { 66_000 } else { 66_001 });
            c(60, &b, Some((6 * e + 2_000, Input0Rated)));
            let (z, z0) = (lk(0, 0, 490), |i| if i == 0 { ok } else { lk(0, 0, 490) });
            c(40, &z0, Some((af(500), Missing)));
            c(40, &|_| z, Some((af(500), Missing)));
            c(60, &|i| v(i, 250_001, 65_000, 490), Some((2_000, Total)));
            c(30, &|i| v(i, 124_000, 37_250, 425), Some((400, Share)));
            c(30, &|i| v(i, 124_000, 37_070, 425), None);
            let ri = |i, d| v(i, 124_000, 35_300, d);
            c(30, &|i| ri(i, 300 + i), Some((400, Rising)));
            c(15, &|i| ri(i, 300 + u32::from(i >= 3)), None);
            c(15, &|i| ri(i, 300 + u32::from(i >= 1)), None);
            let s2 = |i: u32| ri(i, 300 + i.saturating_sub(2));
            c(15, &s2, Some((2 * e + 400, Rising)));
            c(30, &|i| ri(i, 300 + 8 * (i % 2)), None);
            c(30, &|i| v(i, 124_000, 35_100, 300 + i), None);
            c(60, &|_| ok, Some((af(2_001), Repeated)));
            let r1 = |i| lk(180_000 + u32::from(i == 0), 49_300, 490);
            c(60, &r1, Some((e + af(2_001), Repeated)));
            let (mut g, mut hit) = (Guard::default(), (0u32, 0u64));
            for i in 0..40u64 {
                let o = g.check(v(i as u32, 180_000, 45_000, PWM_PERIOD), &Q, i * e);
                assert_eq!(o.fault, None);
                if o.full_duty_low_share {
                    hit = (hit.0 + 1, i * e);
                }
            }
            assert_eq!(hit, (1, 1_000));
            let d = |i| clk(v(i, 180_000, 49_000, 480), 74 + 84 * u32::from(i == 0), 158);
            c(40, &d, Some((e + 1_000, Clock)));
        }
        let mut alt = Q;
        (alt.input0_rated_mw, alt.input0_max_mw, alt.other_rated_mw) = (80_000, 95_000, 120_000);
        let ca = |e, n, t, i0, w| assert_eq!(first(e, &alt, (0..n).map(|i| v(i, t, i0, 400))), w);
        ca(200, 20, 185_000, 78_500, None);
        ca(200, 20, 185_000, 79_000, Some((400, Share)));
        ca(50, 2, 200_000, 95_000, None);
        ca(50, 2, 200_000, 95_001, Some((50, Input0Max)));
        let run = |rows: &[&[(u64, u32, u32)]]| -> u32 {
            let (mut g, mut b) = (Guard::default(), 0u32);
            for (i, &(t, a, n)) in rows.iter().flat_map(|s| s.iter()).enumerate() {
                let f = g.check(clk(ok, a, n), &Q, t).fault;
                assert!(f.is_none() || f == Some(Clock));
                b |= u32::from(f.is_some()) << i;
            }
            b
        };
        assert_eq!([f0(clk(ok, 126, 74)), f0(clk(ok, 204, 204))], [None, None]);
        let bad = [(126, 73), (126, 127), (73, 126), (205, 205)];
        let high = [(204, 205), (205, 126), (u32::MAX, u32::MAX)];
        for (a, n) in bad.into_iter().chain(high) {
            assert_eq!(f0(clk(ok, a, n)), Some((0, Clock)));
        }
        assert_eq!(run(&[&[(0, 158, 158), (50, 74, 74), (100, 74, 126)]]), 4);
        assert_eq!(run(&[&[(0, 204, 204), (50, 74, 205)]]), 2);
        assert_eq!(run(&[&[(0, 158, 158), (50, 205, 158)]]), 2);
        assert_eq!(run(&[&[(0, 205, 204), (50, 74, 204)]]), 3);
        let q1 = [(0, 158, 158), (50, 126, 158), (100, 205, 158)];
        let q2 = [(150, 126, 158), (1049, 126, 158), (1050, 126, 158)];
        assert_eq!(run(&[&q1, &q2]), 0b10_0100);
        let r1 = [(0, 158, 158), (50, 74, 0), (100, 74, 158), (150, 74, 0)];
        let r2 = [(200, 74, 158), (1049, 74, 158), (1050, 74, 158)];
        assert_eq!(run(&[&r1, &r2]), 0b100_1010);
    }
}
