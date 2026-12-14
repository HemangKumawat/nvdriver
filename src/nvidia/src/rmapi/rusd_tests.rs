extern crate std;

use super::*;
use std::vec;
use std::vec::Vec;

const GPU: u32 = 0x0100;
const OTHER: u32 = 0x0200;

/// GSP-RM stand-in: records every SET_DATA_POLL and answers `reply`.
struct Gsp {
    sent: Vec<(u32, PollRequest)>,
    reply: NvStatus,
}

impl Gsp {
    fn new() -> Self {
        Self {
            sent: Vec::new(),
            reply: status::OK,
        }
    }
    fn send(&mut self) -> impl FnMut(u32, PollRequest) -> NvStatus + '_ {
        |gpu, req| {
            self.sent.push((gpu, req));
            self.reply
        }
    }
}

fn req(mask: u64, interval_ms: u32) -> PollRequest {
    PollRequest { mask, interval_ms }
}

fn table() -> Table {
    let mut t = Table::new();
    t.add_buffer(GPU, 0x1000, false, false).unwrap();
    t
}

#[test]
fn parameter_blocks_match_the_615_headers() {
    let p = init_params(true, 0x1_2345_6000);
    assert_eq!(p[0], 1);
    assert_eq!(&p[1..8], &[0; 7]);
    assert_eq!(
        u64::from_le_bytes(p[8..16].try_into().unwrap()),
        0x1_2345_6000
    );
    assert_eq!(init_params(false, 0), [0; 16]);
    let p = set_data_poll_params(req(0x8000_0000_0000_0003, 250));
    assert_eq!(
        u64::from_le_bytes(p[0..8].try_into().unwrap()),
        0x8000_0000_0000_0003
    );
    assert_eq!(u32::from_le_bytes(p[8..12].try_into().unwrap()), 250);
    assert_eq!(&p[12..16], &[0; 4]);
    assert_eq!(shared_data_pages(), 1);
}

#[test]
fn control_sizes_and_flags_follow_the_615_tables() {
    use crate::rmapi::abi::Abi;
    use crate::rmapi::server::control_info_in;
    // (command, size, ROUTE_TO_PHYSICAL): the two internal controls go to GSP-RM, the kernel-side RM answers the rest
    for (cmd, size, physical) in [
        (
            cmd_init_user_shared_data(),
            INTERNAL_PARAMS_BYTES as u32,
            true,
        ),
        (cmd_set_data_poll(), INTERNAL_PARAMS_BYTES as u32, true),
        (CMD_REQUEST_DATA_POLL, 8, false),
        (CMD_REQUEST_POLL_INTERVAL, 4, false),
        (cmd_get_supported_features(), 4, false),
    ] {
        let m = control_info_in(Abi::Gmc, cmd).unwrap_or_else(|| panic!("{cmd:#010x}"));
        assert_eq!(m.param_size, size, "{cmd:#010x}");
        assert_eq!(m.flags & 0x40 != 0, physical, "{cmd:#010x}");
    }
    // 580 numbers the feature query differently and has no interval control
    assert!(control_info_in(Abi::R580, CMD_REQUEST_POLL_INTERVAL).is_none());
    assert_eq!(
        control_info_in(Abi::R580, 0x2080_81ea).map(|m| m.param_size),
        Some(4)
    );
}

#[test]
fn the_default_interval_follows_the_tesla_branding() {
    let mut t: Table = Table::new();
    t.add_buffer(GPU, 1, false, false).unwrap();
    t.add_buffer(OTHER, 2, true, false).unwrap();
    let mut gsp = Gsp::new();
    assert_eq!(t.link(GPU, gsp.send()), status::OK);
    assert_eq!(t.link(OTHER, gsp.send()), status::OK);
    assert_eq!(gsp.sent, [(GPU, req(0, 500)), (OTHER, req(0, 100))]);
    assert_eq!(
        t.add_buffer(GPU, 3, false, false),
        Err(status::INVALID_STATE)
    );
    assert!(t.is_buffer(GPU, 1) && !t.is_buffer(GPU, 2) && !t.is_buffer(OTHER, 1));
}

#[test]
fn an_object_without_a_buffer_is_not_supported() {
    let mut t: Table = Table::new();
    assert_eq!(t.add_object(GPU, 1, 2), status::NOT_SUPPORTED);
}

#[test]
fn allocation_masks_are_united_per_gpu() {
    let mut t = table();
    t.add_buffer(OTHER, 0x2000, false, false).unwrap();
    let mut gsp = Gsp::new();
    assert_eq!(t.add_object(GPU, 1, 0x10), status::OK);
    // an empty mask sends nothing
    assert_eq!(t.alloc_poll(1, 0x10, 0, gsp.send()), status::OK);
    assert!(gsp.sent.is_empty());
    assert_eq!(t.add_object(GPU, 1, 0x11), status::OK);
    assert_eq!(t.alloc_poll(1, 0x11, 0x5, gsp.send()), status::OK);
    assert_eq!(t.add_object(GPU, 2, 0x10), status::OK);
    assert_eq!(t.alloc_poll(2, 0x10, 0x6, gsp.send()), status::OK);
    // the same union again: nothing to send
    assert_eq!(t.add_object(GPU, 2, 0x11), status::OK);
    assert_eq!(t.alloc_poll(2, 0x11, 0x1, gsp.send()), status::OK);
    // another GPU's object does not count here
    assert_eq!(t.add_object(OTHER, 3, 0x10), status::OK);
    assert_eq!(t.alloc_poll(3, 0x10, 0x100, gsp.send()), status::OK);
    assert_eq!(
        gsp.sent,
        [
            (GPU, req(0x5, 500)),
            (GPU, req(0x7, 500)),
            (OTHER, req(0x100, 500))
        ]
    );
    assert_eq!(t.buffer(GPU).unwrap().last_mask, 0x7);
    assert_eq!(t.object_gpu(3, 0x10), Some(OTHER));
}

/// A status GSP-RM returned (`NV_ERR_INVALID_ARGUMENT`): a rejection, unlike the transport's [`UNCONFIRMED`].
const REFUSED: NvStatus = status::INVALID_ARGUMENT;

#[test]
fn a_refused_allocation_poll_drops_the_object_without_an_update() {
    let mut t = table();
    let mut gsp = Gsp::new();
    gsp.reply = REFUSED;
    assert_eq!(t.add_object(GPU, 1, 0x10), status::OK);
    assert_eq!(t.alloc_poll(1, 0x10, 0x3, gsp.send()), REFUSED);
    assert_eq!(t.object_gpu(1, 0x10), None);
    assert_eq!(t.buffer(GPU).unwrap().last_mask, 0);
    // the destructor of the failed object finds nothing to update
    t.remove_object(1, 0x10);
    assert!(!t.needs_reconcile());
}

#[test]
fn request_data_poll_restores_the_mask_on_failure() {
    let mut t = table();
    let mut gsp = Gsp::new();
    assert_eq!(t.add_object(GPU, 1, 0x10), status::OK);
    assert_eq!(t.request_data_poll(1, 0x10, 0x3, gsp.send()), status::OK);
    // unchanged mask: nothing
    assert_eq!(t.request_data_poll(1, 0x10, 0x3, gsp.send()), status::OK);
    gsp.reply = REFUSED;
    assert_eq!(t.request_data_poll(1, 0x10, 0xf, gsp.send()), REFUSED);
    gsp.reply = status::OK;
    // the failed 0xf is not the object's mask: asking for 0x3 again sends nothing
    assert_eq!(t.request_data_poll(1, 0x10, 0x3, gsp.send()), status::OK);
    assert_eq!(gsp.sent, [(GPU, req(0x3, 500)), (GPU, req(0xf, 500))]);
    assert_eq!(t.buffer(GPU).unwrap().last_mask, 0x3);
    assert_eq!(
        t.request_data_poll(9, 9, 1, gsp.send()),
        status::INVALID_STATE
    );
}

#[test]
fn freed_objects_drop_out_of_the_union_once_reconciled() {
    let mut t = table();
    let mut gsp = Gsp::new();
    for (h, m) in [(0x10, 0x1), (0x11, 0x2)] {
        assert_eq!(t.add_object(GPU, 1, h), status::OK);
        assert_eq!(t.alloc_poll(1, h, m, gsp.send()), status::OK);
    }
    assert!(!t.needs_reconcile());
    t.remove_object(1, 0x11);
    assert!(t.needs_reconcile());
    t.reconcile(gsp.send());
    assert!(!t.needs_reconcile());
    t.remove_object(1, 0x10);
    t.reconcile(gsp.send());
    assert_eq!(
        gsp.sent,
        [
            (GPU, req(0x1, 500)),
            (GPU, req(0x3, 500)),
            (GPU, req(0x1, 500)),
            (GPU, req(0x0, 500))
        ]
    );
    // a failed reconcile update leaves the state at what GSP-RM accepted and stays pending; the next one that
    // goes through brings GSP-RM to the union (retry exhaustion: a_failed_reconcile_stays_pending_for_a_few_tries)
    assert_eq!(t.add_object(GPU, 1, 0x12), status::OK);
    assert_eq!(t.alloc_poll(1, 0x12, 0x4, gsp.send()), status::OK);
    gsp.reply = NvStatus(0x65);
    t.remove_object(1, 0x12);
    t.reconcile(gsp.send());
    assert_eq!(t.buffer(GPU).unwrap().last_mask, 0x4);
    assert!(t.needs_reconcile());
    gsp.reply = status::OK;
    t.reconcile(gsp.send());
    assert_eq!(t.buffer(GPU).unwrap().last_mask, 0x0);
    assert!(!t.needs_reconcile());
}

#[test]
fn poll_interval_requests_follow_the_stock_cases() {
    let mut t = table();
    let mut gsp = Gsp::new();
    for h in [0x10, 0x11] {
        assert_eq!(t.add_object(GPU, 1, h), status::OK);
    }
    assert_eq!(t.alloc_poll(1, 0x10, 0x1, gsp.send()), status::OK);
    // below the minimum (and not 0) is refused
    assert_eq!(
        t.request_poll_interval(1, 0x10, 99, gsp.send()),
        status::INVALID_ARGUMENT
    );
    // shorter than the global interval: sent with the last mask at once
    assert_eq!(
        t.request_poll_interval(1, 0x10, 200, gsp.send()),
        status::OK
    );
    // the other object asks for 300: the global 200 is shorter and not its own, nothing to send
    assert_eq!(
        t.request_poll_interval(1, 0x11, 300, gsp.send()),
        status::OK
    );
    // already polling at 200
    assert_eq!(
        t.request_poll_interval(1, 0x11, 200, gsp.send()),
        status::OK
    );
    // longer than the default counts as the default
    assert_eq!(
        t.request_poll_interval(1, 0x11, 5000, gsp.send()),
        status::OK
    );
    // the holder of the global interval relaxes it: the minimum over all objects again (both at default now)
    assert_eq!(t.request_poll_interval(1, 0x10, 0, gsp.send()), status::OK);
    assert_eq!(
        gsp.sent,
        [
            (GPU, req(0x1, 500)),
            (GPU, req(0x1, 200)),
            (GPU, req(0x1, 500))
        ]
    );
    // a refused shorter interval leaves the object's interval as it was
    gsp.reply = REFUSED;
    assert_eq!(t.request_poll_interval(1, 0x10, 150, gsp.send()), REFUSED);
    gsp.reply = status::OK;
    assert_eq!(
        t.request_poll_interval(1, 0x11, 150, gsp.send()),
        status::OK
    );
    t.remove_object(1, 0x11);
    t.reconcile(gsp.send());
    // 0x10 stayed at the default, so the global interval returns to it
    assert_eq!(gsp.sent.last(), Some(&(GPU, req(0x1, 500))));
}

#[test]
fn a_restarted_gsp_rm_is_linked_and_then_asked_for_the_union() {
    let mut t = table();
    let mut gsp = Gsp::new();
    // first boot: the init request only
    assert_eq!(t.link(GPU, gsp.send()), status::OK);
    assert_eq!(gsp.sent, [(GPU, req(0, 500))]);
    assert_eq!(t.add_object(GPU, 1, 0x10), status::OK);
    assert_eq!(t.alloc_poll(1, 0x10, 0x9, gsp.send()), status::OK);
    assert_eq!(
        t.request_poll_interval(1, 0x10, 100, gsp.send()),
        status::OK
    );
    // a freed object whose update could not be sent (GSP-RM down) ...
    assert_eq!(t.add_object(GPU, 1, 0x11), status::OK);
    assert_eq!(t.alloc_poll(1, 0x11, 0x30, gsp.send()), status::OK);
    t.remove_object(1, 0x11);
    gsp.reply = NvStatus(0x40);
    t.reconcile(gsp.send());
    gsp.reply = status::OK;
    gsp.sent.clear();
    // ... is not polled again by the next GSP-RM: init, then the live objects' union
    assert_eq!(t.link(GPU, gsp.send()), status::OK);
    assert_eq!(gsp.sent, [(GPU, req(0, 500)), (GPU, req(0x9, 100))]);
    // a failed init request is ignored as in the stock init path
    gsp.sent.clear();
    gsp.reply = NvStatus(0x40);
    assert_eq!(t.link(GPU, gsp.send()), NvStatus(0x40));
    assert_eq!(t.buffer(GPU).unwrap().last_mask, 0);
    // the refused union of the live objects stays pending: the next reconcile restores their polling
    assert!(t.needs_reconcile());
    gsp.reply = status::OK;
    gsp.sent.clear();
    t.reconcile(gsp.send());
    assert_eq!(gsp.sent, [(GPU, req(0x9, 100))]);
    assert!(!t.needs_reconcile());
    let b = t.take_buffer(GPU).unwrap();
    assert_eq!(b.pages, 0x1000);
    assert_eq!(t.buffer(GPU), None);
    assert_eq!(t.link(GPU, gsp.send()), status::NOT_SUPPORTED);
}

#[test]
fn a_retired_buffer_stays_out_of_every_release_path() {
    let mut t: Table = Table::new();
    t.add_buffer(GPU, 0x1000, false, false).unwrap();
    let b = t.take_buffer(GPU).unwrap();
    // taken: no longer the GPU's buffer, so the last object mapping it may release it (GSP-RM stopped)
    assert!(!t.is_buffer(GPU, b.pages));
    // GSP-RM may still write it: retired, still seen as the buffer, while the GPU has none
    assert!(t.retire(GPU, b.pages));
    assert!(t.is_buffer(GPU, b.pages));
    assert!(!t.is_buffer(OTHER, b.pages));
    assert_eq!(t.buffer(GPU), None);
    // a new buffer of the same GPU is a separate one
    t.add_buffer(GPU, 0x2000, false, false).unwrap();
    assert!(t.is_buffer(GPU, 0x2000) && t.is_buffer(GPU, b.pages));
}

#[test]
fn a_buffer_retired_while_gsp_runs_is_never_unprotected() {
    let mut t: Table = Table::new();
    t.add_buffer(GPU, 0x1000, false, false).unwrap();
    assert!(t.retire_buffer(GPU));
    assert_eq!(t.buffer(GPU), None);
    assert!(t.is_buffer(GPU, 0x1000));
    // nothing left to retire (the host allocator never runs out, so the no-room path is not reached here)
    assert!(!t.retire_buffer(GPU));
    assert!(t.is_buffer(GPU, 0x1000));
}

#[test]
fn an_unconfirmed_poll_request_is_sent_again_even_when_it_matches() {
    let mut t: Table = Table::new();
    t.add_buffer(GPU, 0x1000, false, false).unwrap();
    assert_eq!(t.add_object(GPU, 1, 0x10), status::OK);
    let mut sent = std::vec::Vec::new();
    assert_eq!(
        t.request_data_poll(1, 0x10, 0x4, |_, r| {
            sent.push(r.mask);
            status::OK
        }),
        status::OK
    );
    // 0x8 may have reached GSP-RM without its answer: not a rejection, the object keeps 0x4, the state is unknown
    assert_eq!(
        t.request_data_poll(1, 0x10, 0x8, |_, r| {
            sent.push(r.mask);
            UNCONFIRMED
        }),
        UNCONFIRMED
    );
    // 0x4 again matches the object and last_mask, but GSP-RM may poll 0x8: it is sent
    assert_eq!(
        t.request_data_poll(1, 0x10, 0x4, |_, r| {
            sent.push(r.mask);
            status::OK
        }),
        status::OK
    );
    assert_eq!(sent, [0x4, 0x8, 0x4]);
    // confirmed: an equal request is answered without sending
    assert_eq!(
        t.request_data_poll(1, 0x10, 0x4, |_, _| panic!("sent")),
        status::OK
    );
}

#[test]
fn an_unconfirmed_allocation_leaves_a_pending_update() {
    let mut t: Table = Table::new();
    t.add_buffer(GPU, 0x1000, false, false).unwrap();
    assert_eq!(t.add_object(GPU, 1, 0x10), status::OK);
    assert_eq!(t.alloc_poll(1, 0x10, 0x4, |_, _| UNCONFIRMED), UNCONFIRMED);
    // the object is gone, but GSP-RM may poll 0x4: the GPU has an update pending without anyone's help
    assert_eq!(t.object_gpu(1, 0x10), None);
    assert!(t.needs_reconcile());
    let mut sent = std::vec::Vec::new();
    t.reconcile(|_, r| {
        sent.push(r.mask);
        status::OK
    });
    assert_eq!(sent, [0]);
    assert!(!t.needs_reconcile());
}

#[test]
fn a_failed_reconcile_stays_pending_for_a_few_tries() {
    let mut t: Table = Table::new();
    t.add_buffer(GPU, 0x1000, false, false).unwrap();
    assert_eq!(t.add_object(GPU, 1, 0x10), status::OK);
    assert_eq!(t.alloc_poll(1, 0x10, 0x4, |_, _| status::OK), status::OK);
    t.remove_object(1, 0x10);
    let mut tries = 0u8;
    while t.needs_reconcile() {
        t.reconcile(|_, _| {
            tries += 1;
            status::INVALID_STATE
        });
        assert!(tries <= RECONCILE_RETRIES);
    }
    assert_eq!(tries, RECONCILE_RETRIES);
    // GSP-RM still polls 0x4: the next request sends the union again
    assert_eq!(t.add_object(GPU, 2, 0x20), status::OK);
    let mut sent = std::vec::Vec::new();
    assert_eq!(
        t.request_data_poll(2, 0x20, 0x8, |_, r| {
            sent.push(r.mask);
            status::OK
        }),
        status::OK
    );
    assert_eq!(sent, [0x8]);
}

#[test]
fn a_dup_is_another_reference_to_the_same_object() {
    let mut t: Table = Table::new();
    let mut gsp = Gsp::new();
    t.add_buffer(GPU, 0x1000, false, false).unwrap();
    assert_eq!(t.add_object(GPU, 1, 0x10), status::OK);
    assert_eq!(t.add_alias(1, 0x10, 2, 0x20), status::OK);
    // the copy's controls act on the original's state
    assert_eq!(t.object_gpu(2, 0x20), Some(GPU));
    assert_eq!(t.request_data_poll(2, 0x20, 0x4, gsp.send()), status::OK);
    // the original goes: the copy carries the object on, nothing to reconcile
    t.remove_object(1, 0x10);
    assert_eq!(t.object_gpu(1, 0x10), None);
    assert_eq!(t.object_gpu(2, 0x20), Some(GPU));
    assert!(!t.needs_reconcile());
    // the last reference goes: the object leaves
    t.remove_object(2, 0x20);
    assert_eq!(t.object_gpu(2, 0x20), None);
    assert!(t.needs_reconcile());
    // a source that is no RUSD object needs no alias
    assert_eq!(t.add_alias(3, 0x30, 4, 0x40), status::OK);
    assert_eq!(t.object_gpu(4, 0x40), None);
}

/// A shadow buffer in host memory: offset 0 the 620 shadow, offset 0x1000 what GSP-RM 580 writes.
struct Pages(Vec<u64>);

impl Pages {
    fn new() -> Self {
        Self(vec![0; (SHADOW_PAGES as usize) * 0x1000 / 8])
    }
    fn gsp(&mut self, offset: usize, value: u64) {
        self.0[(0x1000 + offset) / 8] = value;
    }
    fn shadow(&self, offset: usize) -> u64 {
        self.0[offset / 8]
    }
}

impl ShadowIo for Pages {
    fn load(&self, offset: usize) -> u64 {
        self.0[offset / 8]
    }
    fn store(&mut self, offset: usize, value: u64) {
        self.0[offset / 8] = value;
    }
}

#[test]
fn shadow_blocks_follow_the_580_and_620_headers() {
    // ends of the last 580 block and the last copied 620 block, inside each release's `sizeof(NV00DE_SHARED_DATA)`
    let last = SHADOW_BLOCKS[SHADOW_BLOCKS.len() - 1];
    assert_eq!(last.0 + last.2, SHARED_DATA_BYTES_580);
    assert!(last.1 + last.2 <= SHARED_DATA_BYTES_620);
    assert_eq!(SHARED_DATA_BYTES_620 as u64, 0xc70); // the length stock 620.73.04 nvidia-smi maps
    const { assert!(SHARED_DATA_BYTES_580 <= 0x1000 && SHARED_DATA_BYTES_620 <= 0x1000) };
    for w in SHADOW_BLOCKS.windows(2) {
        // ascending and disjoint in both layouts, 8-byte aligned
        assert!(w[0].0 + w[0].2 <= w[1].0 && w[0].1 + w[0].2 <= w[1].1);
    }
    for (s, d, n) in SHADOW_BLOCKS {
        assert_eq!((s % 8, d % 8, n % 8), (0, 0, 0));
    }
    // the fields nvidia-smi's power.draw, power.draw.instant and temperature.gpu read (620.73.04 offsets)
    let dst = |src: usize| SHADOW_BLOCKS.iter().find(|b| b.0 == src).map(|b| b.1);
    assert_eq!(dst(2280), Some(2296)); // powerLimitGpu
    assert_eq!(dst(2296), Some(2312)); // temperatures[RUSD_TEMPERATURE_TYPE_GPU]
    assert_eq!(dst(2424), Some(2472)); // avgPowerUsage
    assert_eq!(dst(2448), Some(2496)); // instPowerUsage
    assert_eq!(dst(2472), Some(2520)); // powerPolicyStatus
                                       // clkPublicDomainInfos (580 +72, 620 +72) changed type: never copied
    assert!(SHADOW_BLOCKS.iter().all(|b| b.0 != 72 && b.1 != 72));
    assert_eq!((buffer_pages(true), object_bytes(true)), (2, 3184));
}

#[test]
fn refresh_shadow_translates_published_blocks_only() {
    let mut p = Pages::new();
    let seq = SEQ_START + 2;
    // avgPowerUsage, instPowerUsage, temperatures[GPU]: valid sequence numbers and sentinel data
    p.gsp(2424, seq);
    p.gsp(2432, 0x1111_2222_3333_4444);
    p.gsp(2440, 0x5555);
    p.gsp(2448, seq + 2);
    p.gsp(2456, 0x0001_d4c0_0002_bf20);
    p.gsp(2296, 1234); // a plain (pre-seq) timestamp is valid too
    p.gsp(2304, 0x2e00);
    // a write in progress (odd) and the clock block are not published
    p.gsp(2472, seq + 1);
    p.gsp(2480, 0x99);
    p.gsp(72, seq);
    p.gsp(80, 0x7777);
    assert_eq!(refresh_shadow(&mut p), 3);
    assert_eq!(
        (p.shadow(2472), p.shadow(2480), p.shadow(2488)),
        (seq, 0x1111_2222_3333_4444, 0x5555)
    );
    assert_eq!(
        (p.shadow(2496), p.shadow(2504)),
        (seq + 2, 0x0001_d4c0_0002_bf20)
    );
    assert_eq!((p.shadow(2312), p.shadow(2320)), (1234, 0x2e00));
    assert_eq!((p.shadow(2520), p.shadow(2528)), (0, 0)); // powerPolicyStatus stays invalid
    assert_eq!((p.shadow(72), p.shadow(80)), (0, 0)); // clkPublicDomainInfos stays invalid
                                                      // nothing new: nothing copied; a new sequence number is copied again
    assert_eq!(refresh_shadow(&mut p), 0);
    p.gsp(2472, seq + 2);
    p.gsp(2480, 0x42);
    assert_eq!(refresh_shadow(&mut p), 1);
    assert_eq!((p.shadow(2520), p.shadow(2528)), (seq + 2, 0x42));
    // the 620-only blocks (memBankRemap at 2440, procUtil at 2656) are never written
    assert!((2440..2472).step_by(8).all(|o| p.shadow(o) == 0));
    assert!((2656..3184).step_by(8).all(|o| p.shadow(o) == 0));
}

/// GSP-RM rewrites a block while it is copied: the shadow is not published with the torn copy.
struct Racing {
    pages: Pages,
    /// GSP page offset whose timestamp advances on every load of `trigger`.
    seq_at: usize,
    trigger: usize,
}

impl ShadowIo for Racing {
    fn load(&self, offset: usize) -> u64 {
        self.pages.load(offset)
    }
    fn store(&mut self, offset: usize, value: u64) {
        self.pages.store(offset, value);
        if offset == self.trigger {
            let at = 0x1000 + self.seq_at;
            self.pages.0[at / 8] += 2;
        }
    }
}

#[test]
fn refresh_shadow_does_not_publish_a_torn_copy() {
    let mut r = Racing {
        pages: Pages::new(),
        seq_at: 2448,
        trigger: 2504, // the shadow's instPowerUsage data word: every copy races a GSP-RM update
    };
    r.pages.gsp(2448, SEQ_START);
    r.pages.gsp(2456, 7);
    assert_eq!(refresh_shadow(&mut r), 0);
    assert_eq!(r.pages.shadow(2496), TIMESTAMP_WRITE_IN_PROGRESS);
    assert!(!seq_valid(TIMESTAMP_WRITE_IN_PROGRESS));
    // once GSP-RM leaves it alone, the next call publishes it
    r.trigger = usize::MAX;
    assert_eq!(refresh_shadow(&mut r), 1);
    assert_eq!(r.pages.shadow(2496), r.pages.load(0x1000 + 2448));
}

/// GSP-RM writes the 580 layout where `rusd_link` points it and `refresh_shadow` reads it from there, whatever the
/// kernel's page size: the buffer is `SHADOW_PAGES` native pages of one DMA range, and the kernel resolves page `i`
/// to `base + (i << PAGE_SHIFT)` (`nv_rs_rmapi_os_page_dma`).
#[test]
fn shadow_gsp_dma_is_where_refresh_shadow_reads_for_any_page_size() {
    let base = 0x1_2340_0000u64;
    // a 4 KiB-page kernel: page 1, the address GSP-RM was given before
    assert_eq!(shadow_gsp_dma(base), base + (1 << 12));
    for page_shift in [12u32, 16] {
        let mut p = Pages(vec![0; ((SHADOW_PAGES as usize) << page_shift) / 8]);
        let at = (shadow_gsp_dma(base) - base) as usize;
        assert!(at + SHARED_DATA_BYTES_580 <= p.0.len() * 8);
        // GSP-RM publishes temperatures[GPU] at its 580 offset
        p.0[(at + 2296) / 8] = SEQ_START + 2;
        p.0[(at + 2304) / 8] = 0x2e00;
        assert_eq!(refresh_shadow(&mut p), 1, "page shift {page_shift}");
        assert_eq!((p.shadow(2312), p.shadow(2320)), (SEQ_START + 2, 0x2e00));
    }
}

#[test]
fn kernel_poll_mask_persists_across_user_objects_and_relinks() {
    let mut t: Table = Table::new();
    let mut sent = Vec::new();
    t.add_buffer(1, 0x100, false, false).unwrap();
    assert_eq!(
        t.link(1, |gpu, req| {
            sent.push((gpu, req));
            status::OK
        }),
        status::OK
    );
    assert_eq!(
        t.set_kernel_poll_mask(1, KERNEL_TELEMETRY_MASK, |gpu, req| {
            sent.push((gpu, req));
            status::OK
        }),
        status::OK
    );
    assert_eq!(sent.last().unwrap().1.mask, KERNEL_TELEMETRY_MASK);

    // User object adds PROC_UTIL, then leaves -> mask returns to KERNEL_TELEMETRY_MASK, not 0.
    assert_eq!(t.add_object(1, 10, 20), status::OK);
    assert_eq!(
        t.alloc_poll(10, 20, POLL_PROC_UTIL, |gpu, req| {
            sent.push((gpu, req));
            status::OK
        }),
        status::OK
    );
    assert_eq!(
        sent.last().unwrap().1.mask,
        KERNEL_TELEMETRY_MASK | POLL_PROC_UTIL
    );
    t.remove_object(10, 20);
    t.reconcile(|gpu, req| {
        sent.push((gpu, req));
        status::OK
    });
    assert_eq!(sent.last().unwrap().1.mask, KERNEL_TELEMETRY_MASK);

    // Re-link after suspend automatically restores kernel_mask.
    assert_eq!(
        t.link(1, |gpu, req| {
            sent.push((gpu, req));
            status::OK
        }),
        status::OK
    );
    assert_eq!(sent.last().unwrap().1.mask, KERNEL_TELEMETRY_MASK);
}

#[test]
fn read_r620_telemetry_decodes_cl00de_offsets_and_rejects_unwritten() {
    let mut p = Pages::new();
    // Unwritten buffer yields all None.
    assert_eq!(read_r620_telemetry(&p), RusdTelemetry::default());

    let ts = SEQ_START + 4;
    // clkPublicDomainInfos @ 72: GPC actual=2610_000 kHz, MCLK target=14001 MHz, VIDEO target=1850 MHz
    p.0[72 / 8] = ts;
    p.0[80 / 8] = (2_610_000u64 << 32) | 2500u64;
    p.0[88 / 8] = 14_001u64;
    p.0[96 / 8] = 1_850u64;
    // clkThrottleInfo @ 112: reasonMask = 0x05
    p.0[112 / 8] = ts;
    p.0[120 / 8] = 0x05;
    // perfDevUtil @ 1992: gpu=87, mem=63, nvenc=42, nvdec=19
    p.0[1992 / 8] = ts;
    p.0[2000 / 8] = (63u64 << 32) | 87u64;
    p.0[2008 / 8] = 42u64;
    p.0[2016 / 8] = 19u64;
    // memEcc @ 2040: corrVol=3, uncorrVol=0
    p.0[2040 / 8] = ts;
    p.0[2048 / 8] = 3;
    p.0[2064 / 8] = 0;
    // perfCurrentPstate @ 2280: P0 = 0x1
    p.0[2280 / 8] = ts;
    p.0[2288 / 8] = 0x1;
    // powerLimitGpu @ 2296: requested=300000 mW, enforced=295000 mW
    p.0[2296 / 8] = ts;
    p.0[2304 / 8] = (295_000u64 << 32) | 300_000u64;
    // temperatures[GPU] @ 2312: 52.5 C = 52*256 + 128 = 13440
    p.0[2312 / 8] = ts;
    p.0[2320 / 8] = (52 * 256 + 128) as u64;
    // avgPowerUsage @ 2472: 185_400 mW; instPowerUsage @ 2496: 212_500 mW
    p.0[2472 / 8] = ts;
    p.0[2480 / 8] = 185_400;
    p.0[2496 / 8] = ts;
    p.0[2504 / 8] = 212_500;
    // pciBusData @ 2536: packed PCIE_GEN_INFO 0x0044_4000 (CURR_LEVEL bits 19:16 = 4 -> Gen5),
    // data[2]=crc=2, data[6]=nonfatal=1 (must NOT inflate fatal), data[7]=fatal=0.
    p.0[2536 / 8] = ts;
    p.0[2544 / 8] = 0x0044_4000u64;
    p.0[2552 / 8] = 2u64;
    p.0[2568 / 8] = 1u64;
    // fanCoolerStatus @ 2584: fan0=1450, fan1=1420
    p.0[2584 / 8] = ts;
    p.0[2592 / 8] = (1420u64 << 32) | 1450u64;

    let got = read_r620_telemetry(&p);
    assert_eq!(got.gpc_mhz, Some(2610));
    assert_eq!(got.mem_mhz, Some(14001));
    assert_eq!(got.video_mhz, Some(1850));
    assert_eq!(got.throttle_reasons, Some(0x05));
    assert_eq!(got.gpu_util_pct, Some(87));
    assert_eq!(got.mem_util_pct, Some(63));
    assert_eq!(got.nvenc_util_pct, Some(42));
    assert_eq!(got.nvdec_util_pct, Some(19));
    assert_eq!(got.ecc_corrected, Some(3));
    assert_eq!(got.ecc_uncorrected, Some(0));
    assert_eq!(got.pstate, Some(0));
    assert_eq!(got.power_cap_uw, Some(295_000_000));
    assert_eq!(got.temp_mc, Some(52_500));
    assert_eq!(got.power_uw, Some(185_400_000));
    assert_eq!(got.inst_power_uw, Some(212_500_000));
    assert_eq!(got.pcie_gen, Some(5));
    assert_eq!(got.pcie_corr_errors, Some(2));
    assert_eq!(got.pcie_fatal_errors, Some(0));
    assert_eq!(got.fan_rpm_0, Some(1450));
    assert_eq!(got.fan_rpm_1, Some(1420));

    // Actual fatal counter (data[7], upper 32 bits of word at +32) is reported on its own.
    p.0[2568 / 8] = (3u64 << 32) | 1u64;
    assert_eq!(read_r620_telemetry(&p).pcie_fatal_errors, Some(3));

    // Overflowing raw S24.8 temperature (1_099_520_000 -> 4_295_000_000 mC) must NOT wrap into valid range.
    p.0[2320 / 8] = 1_099_520_000u64;
    assert_eq!(read_r620_telemetry(&p).temp_mc, None);

    // Write-in-progress timestamp (odd sequence) rejects that block cleanly.
    p.0[2312 / 8] = SEQ_START + 5;
    p.0[2320 / 8] = (52 * 256 + 128) as u64;
    assert_eq!(read_r620_telemetry(&p).temp_mc, None);
}

#[test]
fn failed_initial_kernel_poll_mask_is_retained_and_retried_by_reconcile() {
    let mut t: Table = Table::new();
    t.add_buffer(1, 0x100, false, false).unwrap();
    assert_eq!(t.link(1, |_, _| status::OK), status::OK);

    // Initial kernel poll mask RPC fails transiently; desired mask must remain set and dirty.
    assert_eq!(
        t.set_kernel_poll_mask(1, KERNEL_TELEMETRY_MASK, |_, _| status::TIMEOUT),
        status::TIMEOUT
    );
    let mut retried = Vec::new();
    assert_eq!(
        t.reconcile(1, |gpu, req| {
            retried.push((gpu, req));
            status::OK
        }),
        status::OK
    );
    assert_eq!(retried.len(), 1);
    assert_eq!(retried[0].1.mask, KERNEL_TELEMETRY_MASK);
}
