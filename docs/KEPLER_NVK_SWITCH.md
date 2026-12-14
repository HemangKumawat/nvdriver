# NVIDIA Vulkan on Kepler: NVK works, the proprietary driver does not

Date: 2026-12-10
Host: `amdsrv`, `192.168.4.5`, Ubuntu 24.04.2, kernel `6.8.0-58-generic`, bare metal.
Card: GeForce GTX 770, GK104, compute capability 3.0 (sm_30).

## The result in one table

| Stack on the GTX 770 | Vulkan device | Compute correctness | ZONOS3 ZAC decode | Growth |
|---|---|---|---|---|
| NVIDIA proprietary 470.256.02 | `NVIDIA GeForce GTX 770` | **10/10 correct** (corrected probe) | segfaults (mechanism unknown) | **+2.00 s/iteration** on the separate ZONOS3 path |
| **Mesa NVK 25.2.8 + nouveau** | `GeForce GTX 770 (NVK GK104)` | **12/12 correct** | 31.73 s, 31.74 s, 31.80 s, 31.81 s | **flat** |
| AMD Kaveri / RADV (control) | `AMD Radeon R7 Graphics (RADV KAVERI)` | 8/8 correct | 2.11 s, 2.11 s, 2.13 s, 2.18 s | flat |

The proprietary driver's simple Vulkan compute path is **correct** (the earlier
"4/10, 6 dispatches silently dropped" result was a probe artifact -- it
reused a signalled fence without resetting it, so the readback raced the
dispatch; see `KEPLER_VULKAN_ROOTCAUSE.md`). What is still wrong on it is the
**ZAC decode path**, which segfaults with its mechanism still unexplained,
and the timeline-semaphore path, which can deadlock the host. NVK on the same
card, same host, same workload, is **correct and stable**, but 15x slower than
the Kaveri.

## How to switch the GTX 770 to NVK

Kepler needs no signed firmware under nouveau, so this is a configuration
change, not new driver code.

```sh
# 1. Let nouveau own the card. The nvidia modules must not claim it.
sudo modprobe -r nvidia_uvm nvidia_modeset nvidia_drm nvidia

# 2. nouveau's dependencies must be loaded first on this kernel.
#    drm_gpuvm must export drm_gpuva_* and mxm-wmi must be present, or
#    insmod nouveau fails with "Unknown symbol in module".
sudo modprobe drm_gpuvm
sudo modprobe mxm-wmi
sudo insmod "$(modinfo -F filename nouveau)"     # modprobe nouveau fails on this host

# 3. Use NVK rather than the proprietary ICD.  Scope the override to the
#    command so a later Kaveri run can still discover RADV.
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/nouveau_icd.json \
  ./run-remote.sh --gtx770
```

`run-remote.sh` is **not** part of upstream ZONOS3-Mini; it is an untracked,
host-local deployment helper used for these measurements, so it has no
public URL. On the measurement host it was
`/mnt/build/src/ai/ZONOS3-Mini/run-remote.sh`. The upstream source is
[Zyphra/ZONOS3-Mini](https://github.com/Zyphra/ZONOS3-Mini), and its native
server build and model setup are documented in
[`servers/ggml/README.md`](https://github.com/Zyphra/ZONOS3-Mini/blob/main/servers/ggml/README.md).
Run the helper from the deployment checkout that contains it. It expects:

- an upstream checkout with submodules at `$HOME/zonos3`;
- the Vulkan server built at
  `$HOME/zonos3/servers/ggml/build-vulkan/zonos3-server`; and
- the GGUF models at `$HOME/zonos3/zonos3-models/gguf` (or
  `ZONOS3_MODEL_DIR` pointing to them).

Those are the paths used by the helper on `amdsrv`; override the model
location with `ZONOS3_MODEL_DIR` when it differs.

`modprobe nouveau` fails on this host with
`could not find module by name='off'`. That is a kmod alias-expansion quirk
unrelated to nouveau; `insmod` with the real path works.

Note: nouveau becomes the primary console framebuffer device
(`fb0: nouveaudrmfb frame buffer device`), so it cannot be unloaded without a
reboot. Plan the switch accordingly.

### Verification

Build the correctness probe and the exact shader path it reads before running
it. From this `nvdriver` repository checkout:

```sh
cd analysis/closed-driver-470

glslangValidator -V probes/probe.comp -o /tmp/probe.spv
gcc -O2 -o /tmp/execprobe probes/execprobe.c -lvulkan -ldl

# Run from /tmp so the command below is independent of the checkout layout.
cd /tmp

# NVK enumerates the card
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/nouveau_icd.json vulkaninfo --summary
#   deviceName = GeForce GTX 770 (NVK GK104)
#   apiVersion = 1.2.318

# and computes correctly
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/nouveau_icd.json \
    /tmp/execprobe 0x10de 0x1184 12
#   12/12 correct
```

## Why NVK is slow here, and whether that matters

NVK is correct but 15x slower than the Kaveri on this workload (RTF 20.7 vs
1.38). The reasons are visible in ggml's own device report:

```
GTX 770 / NVK:   warp size: 32 | shared memory: 49152 | int dot: 0 | matrix cores: none
Kaveri / RADV:  warp size: 64 | shared memory: 65536 | int dot: 0 | matrix cores: none
```

Kepler has 32-wide subgroups and 48 KiB of shared memory per workgroup versus
the Kaveri's 64 and 64 KiB. ggml's flash-attention tuning branches on exactly
these (`get_fa_tuning_params_scalar`): a 32-wide subgroup disables the
row-split path and halves the usable workgroup width, and the smaller shared
memory budget caps the tile sizes. The flash-attention path is what the ZAC
decoder spends its time in.

So: **NVK makes the GTX 770 correct, not fast.** For ZONOS3 the Kaveri remains
the right device.

## Recommendation for this host

- **Vulkan workload: use the AMD Kaveri (RADV).** Correct, flat, faster than
  realtime, and it leaves the 770 free.
- **NVIDIA Vulkan on the 770: only via NVK**, if it is needed at all, accepting
  the performance cost.
- **Keep the proprietary driver for CUDA only.** sm_30 CUDA is correct on the
  470 driver (bit-exact, measured, both the cubin and the PTX JIT paths), and
  CUDA 10.2 is the ceiling anyway.

## What this says about the project

**Correction (2026-12-11).** An earlier version of this document said the
proprietary 470 driver's Vulkan compute path "drops work on Kepler". That was
wrong: it was an artifact of the probes, which reused a signalled fence
without resetting it, so the host readback raced the dispatch. With the fence
reset and the submit and wait results checked, the 470 driver's simple Vulkan
compute path is **correct** — 10/10 in both probes, 0.03-0.30 ms per dispatch.
See `KEPLER_VULKAN_ROOTCAUSE.md` for the corrected measurement.

What is still observed is different and narrower: the ZONOS3 ZAC decode
**segfaults** on the proprietary driver (with a `dmesg` segfault in
`libc`/`libGLX_nvidia`), and the timeline-semaphore path can deadlock the
host. The simple storage-buffer dispatch path the probes exercise is not
affected.

That still makes the 470 line worth REA, for a different reason. The 470
module is unstripped with 38,640 `_nv*rm` symbols and analyses cleanly, and
the 470 `.run` ships the complete **UVM** source, including Kepler's page-table
implementation and the `hwref/kepler/gk104/dev_mmu.h` bit layout, while the
per-chip HAL is a function-pointer table whose bodies carry diagnostic names.
So a Kepler HAL is a bounded REA target with a published oracle for half of it.

Two points for the clean-room driver:

1. **The PTX ISA ceiling is a real, separate limit.** The embedded JIT accepts
   PTX ISA up to 7.4 and rejects 7.5+, and `ptxas` can target sm_30 only up
   to the CUDA 10.2 toolkit, so sm_30 SASS generation is capped at 10.2
   regardless of driver. A driver owning its own JIT lifts the first half of
   that.
2. **A segfault is not a silent failure, but it is still a failure.** The
   ZAC decode crash is visible rather than silent, so it is a far smaller
   correctness problem than the withdrawn dispatch-drop claim — but it still
   makes the proprietary Vulkan path unusable for this workload, and the
   timeline-semaphore deadlock remains a host-stability hazard.

## Files

| Path | What |
|---|---|
| `analysis/closed-driver-470/probes/execprobe.c` | correctness check (dispatch + readback + compare) |
| `analysis/closed-driver-470/probes/coherency.c` + `marker.comp` | classifies successful-but-invisible output as ambiguous rather than claiming a missing dispatch |
| `docs/KEPLER_VULKAN_ROOTCAUSE.md` | full root-cause analysis, with the corrections |
| `docs/INCIDENT-amdsrv-2026-12-09.md` | first incident (my unbounded wait) |
| `docs/INCIDENT-amdsrv-2026-12-09-nvidia-deadlock.md` | second incident (driver deadlock on close) |
