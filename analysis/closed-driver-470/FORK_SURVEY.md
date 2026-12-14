# Complementary work in other forks

Date: 2026-12-11
Scope: all **1,010** forks of `nvdriver/nvdriver` (GitHub API, `repos/*/forks`,
pages 1..11) and their **2,524** branches, plus every upstream PR and issue.

## The short version

**Nobody else is working on Kepler.** Across 1,010 forks and 2,524 branches, the
only branches naming Kepler, `GK10x`, Fermi or `GF10x` are this repository's own
(`superbudvar/nvdriver`: `feature/kepler-470-oracle`, `docs/kepler-470-oracle`,
`feature/kepler-analysis-notes`).

What *does* exist is a lot of **pre-Maxwell and pre-GSP bring-up work on the
generation immediately above Kepler**, and one independent Kepler REA that
cross-checks this repository's findings.  Both are directly reusable.

| Fork / branch | What it is | Relevance to Kepler |
|---|---|---|
| `randomchaos7800-hub/nvdriver@gp102-1080ti` | 118 commits ahead. A **GP102 (Pascal) / GP107 (Maxwell1) bring-up** submitted upstream as a **stacked PR series**: #545 (CUDA runtime), #530 (GPU Boost 3.0), #483 (PMU fan curve / memory-clock thermal safety), #524 (pre-GSP PCIe link retrain through the XP block), #568 (UVM `GPU_CACHEABLE` + L2 evict), #612 (gpu-nice worker spin). | The **template** for landing a pre-Maxwell generation in this project: one stacked PR per subsystem, each with its own oracle. |
| `volh/nvdriver@gp107-laptop` | 82 commits ahead, no upstream PR. A complete **GP107 module set**: `gp107_acr.rs`, `gp107_pmu.rs`, `gp107_firmware.rs`, `gp107_gr.rs`, `gp107_display_probe.rs`, and eight `gp107_clock_*.rs` files, plus `docs/GP107-LAPTOP.md`. | **The three Kepler blockers are already solved for Maxwell1 here**: ACR, PMU and signed firmware. A Kepler HAL would build on these modules rather than start over. |
| `boondocklabs/nvdriver@gp104-power` | 420 commits ahead. GP104 (Maxwell) **clock bring-up**, documented in `docs/GP104_CLOCK_BRINGUP.md`. | Its method is the one to copy: **offline comparison against a stock 580 `mmiotrace` at each board-object group upload, matching every byte**, with the board ROM and stock firmware kept out of the repository. |
| `boondocklabs/nvdriver@loom-gp104-acr` | 236 commits ahead. A native-Rust port (no Linux C shim) that brings over "the portable ACR, SEC2, and WPR helpers from upstream PR #358". | The **ACR/SEC2/WPR helper** layer a Kepler boot path needs, already ported to Rust. |
| `boondocklabs/nvdriver@pure-rust`, `@loom-gp107-on-pure-rust` | The native-Rust migration: the `kernel-open/` C shim ported to Rust. | Answers upstream principle 4 ("keep C minimal & stateless") for the whole driver. |
| `darkmaniac7/nvdriver-ga100-cmp@ga100-ampere` | A **whole-generation** bring-up (GA100 / CMP 170HX), upstream PR #378 (closed). | The precedent for bringing up an entire new generation in one PR series. |
| `LIghtJUNction/nvdriver` | Tooling and CI fixes (mostly merged upstream: #1300, #1304, #1322-#1324, and an `fix/r580-firmware-auto-fallback` branch). | Small, mergeable improvements. |
| `gdevenyi/nvdriver@fermi-gf106-bringup` | 8 commits ahead. **Opt-in GF106 (Fermi) bring-up** with per-FBPA VRAM sizing and thermal telemetry, through four rounds of CodeRabbit review. | The **closest precedent to Kepler by architecture**: a pre-Maxwell, legacy-RM generation, landed *opt-in*. |

## The one genuinely Kepler-specific artefact

`s-b-repo/nvdriver` has two Kepler branches:

* `feat/upstream-kepler-control-validation` — "test(arch): identify Kepler GK208
  from saved boot registers", plus `reports/kepler-gk208-470-class-and-arch-REA.md`.
* `feat/drm-kepler-offline-validation` — the same plus an open DRM/NVKMS stack.

That report is an **independent REA of the same 470 driver** (against
`nv-kernel.o_binary`, SHA-256 `f1a669292097e62ae6255cf5a62b5068cd5fe8a4157e5d0c38852d57d5038a43`)
and it confirms every class ID derived in this repository:

| Role | `s-b-repo` | this repository |
|---|---|---|
| channel | `0xa06f` (also `0xa16f`, `0xa26f`) | `0xa06f` (also `0xa16f`) |
| 3D | `0xa097` (also `0xa197`, `0xa297`) | `0xa097` |
| compute | `0xa0c0` (also `0xa1c0`) | `0xa0c0` |
| DMA copy | `0xa0b5` | `0xa0b5` |
| UVM tuple | `(0xa06f, 0xa0b5, 0xa0c0, 0)` | `(0xa06f, 0xa0b5, 0xa0c0, 0)` |

It also confirms the **boot0** decode: for a GK208 whose `PMC_BOOT_0` is
`0x108120a1`, `boot0_arch` = `(((boot0 >> 3) & 0x20) | ((boot0 >> 24) & 0x1f)) << 4`
= **0x100** and `boot0_impl` = **8**.

### The correction it forces

`s-b-repo` reports that the 470 driver **does** use `PMC_BOOT_42`, through an
**82-row × 12-byte `(architecture, implementation, soc)` table** (row 22 =
`(0x10, 0x08)` = GK208, row 23 = `(0x10, 0x06)` = GK106, row 24 =
`(0x11, 0x07)` = GM107), selected by `_nv026030rm` with

```
SHR $0x14,%eax ; AND $0xf,%eax     -> implementation = (boot42 >> 20) & 0xf
SHR $0x18,%r13d ; AND $0x1f,%r13d   -> architecture  = (boot42 >> 24) & 0x1f
CMP RAX,0x52                         -> 82 rows
```

Verified in this repository's own copy of the 470 module: `_nv026030rm` is
present and contains exactly those instructions.  So the earlier finding here —
"the 470 module has no `PMC_BOOT_42` reference at all" — is **wrong**, and the
admission path is simpler than that finding implied: the 470 chip table has the
same `(architecture, implementation, soc)` shape as this repository's 580
`CHIPS` table, and Kepler's `PMC_BOOT_42` architecture is **`0x10`**, one below
the 580's Maxwell1 `0x11`.

Both encodings agree, because the boot0 architecture field is the same value
scaled: boot0 `0x100` = boot42 `0x10`.

One chip name in the quoted fork report is wrong: local Nouveau's chipset
table maps boot0 chipset `0x106` to **GK208B**, not GK106.  The tuple itself,
`(0x10, 0x06)`, is correct; `evidence/Kepler470PerChipClasses.txt` records the
corrected per-chip class mapping.

## What this changes for the plan

1. **The admission path is not a new mechanism.**  It is the existing
   `(architecture, implementation, soc)` gate with the 470's 82-row table, and
   `ArchFamily::from_boot42_arch` needs a `0x10 => Kepler` arm alongside the
   boot0 `0x100..=0x10f => Kepler` arm.
2. **The boot path has a template.**  `volh`'s `gp107_acr.rs` / `gp107_pmu.rs` /
   `gp107_firmware.rs` and `boondocklabs`'s ACR/SEC2/WPR helpers are the
   Maxwell1 and Rust-port equivalents of what Kepler needs.
3. **The method for landing it is upstream's stacked-PR series**, as
   demonstrated by `randomchaos7800-hub`'s #545 / #530 / #483 / #524 / #568.
4. **The oracle method for board data is `boondocklabs`'s**: byte-exact
   comparison against a stock `mmiotrace` per board-object group upload, with
   the ROM and firmware kept out of the repository.
5. **A pre-Maxwell generation has already been landed once** — gdevenyi's
   opt-in Fermi GF106 bring-up, after four rounds of CodeRabbit review.  That
   is the closest precedent for Kepler by architecture, and it shows the
   opt-in shape upstream accepts.
