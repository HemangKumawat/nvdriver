use super::*;

fn region(base: u64, limit: u64, reserved: u64, performance: u32) -> FbRegion {
    FbRegion {
        base,
        limit,
        reserved,
        performance,
        tag: 0,
        support_compressed: true,
        support_iso: true,
        protected: false,
    }
}

/// The RTX 4090's user register access map as stock 615 reserves it [O] (FB_STATS_GET `ACCESS_MAP` 524288).
const ACCESS_MAP: u64 = 0x8_0000;

fn total(regions: &[FbRegion], access_map: u64) -> Option<u64> {
    PmaRegions::of(regions).map(|p| p.total(access_map))
}

#[test]
fn rtx4090_reserved_heap_parts() {
    // the RTX 4090's heap region as GSP-RM 615 reported it in trial 615-8
    let usable = 0x5_f243_0000 - 0x61e_0000;
    // PTEs 0x2f62000 + 0x2f7000 (64 KiB big pages), 1 + 2 MiB, 448 KiB runlists, 39 MiB contexts, 1 MiB UVM, rounded
    // to 64 KiB
    assert_eq!(reserved_heap(usable, 0), 0x5dd_0000);
    // stock's PAGE_PTE entry on this card [O] (`NV_FB_ALLOC_RM_INTERNAL_OWNER_PAGE_PTE`, FB_STATS_GET) for its usable
    // size, 0x3c0000 (console region) smaller at the bottom
    let stock_usable = 0x5_f243_0000 - 0x65a_0000;
    let pte = |u: u64| round_up(u / 0x1000 * 8, 0x1000) + round_up(u / BIG_PAGE * 8, 0x1000);
    assert_eq!(pte(stock_usable), 52_781_056);
    // with the access map, stock's usable size gives stock's reserved heap [O] (`cpu.reserved_heap` 98893824)
    assert_eq!(reserved_heap(stock_usable, ACCESS_MAP), 98_893_824);
    assert_eq!(reserved_heap(usable, ACCESS_MAP), 0x5e5_0000);
}

#[test]
fn pma_total_carves_the_reservation_from_the_usable_region() {
    let regions = [
        region(0, 0x61d_ffff, 0x61e_0000, 0),
        region(0x61e_0000, 0x5_f242_ffff, 0, 1),
        region(0x5_f243_0000, 0x5_ff3f_ffff, 0xcfd_0000, 0),
    ];
    let usable = 0x5_f243_0000 - 0x61e_0000;
    assert_eq!(
        PmaRegions::of(&regions),
        Some(PmaRegions {
            usable,
            largest: usable
        })
    );
    assert_eq!(total(&regions, 0), Some(usable - 0x5dd_0000));
    assert_eq!(total(&regions, ACCESS_MAP), Some(usable - 0x5e5_0000));
    // the stock total on this card [O] is 0x5e6010000: 0x3f0000 not yet accounted (CPU-RM reserved memory, console
    // region; see the module notes)
    assert_eq!(usable - 0x5e5_0000 - 0x5_e601_0000, 0x3f_0000);
    // no region table: no total
    assert_eq!(PmaRegions::default().total(ACCESS_MAP), 0);
}

#[test]
fn no_usable_region_and_no_region_large_enough() {
    assert_eq!(
        PmaRegions::of(&[region(0, 0xfff_ffff, 0x1000_0000, 0)]),
        None
    );
    // a small FB: the reservation is capped at half the usable memory and still carved from the one region
    assert_eq!(reserved_heap(0x40_0000, 0), 0x20_0000);
    assert_eq!(reserved_heap(0x40_0000, ACCESS_MAP), 0x20_0000);
    assert_eq!(total(&[region(0, 0x3f_ffff, 0, 0)], 0), Some(0x20_0000));
    // three 20 MiB regions: the reservation is capped at 30 MiB and fits none of them, so nothing is carved
    let mib = 1u64 << 20;
    let three = [
        region(0, 20 * mib - 1, 0, 0),
        region(20 * mib, 40 * mib - 1, 0, 0),
        region(40 * mib, 60 * mib - 1, 0, 0),
    ];
    assert_eq!(reserved_heap(60 * mib, 0), 30 * mib);
    assert_eq!(total(&three, 0), Some(60 * mib));
    // a protected region does not hold the reservation, but still counts as usable
    let mut prot = [region(0, 0x3f_ffff, 0, 0)];
    prot[0].protected = true;
    assert_eq!(total(&prot, 0), Some(0x40_0000));
}
