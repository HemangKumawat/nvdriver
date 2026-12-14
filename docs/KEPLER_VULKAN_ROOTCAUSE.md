# The NVIDIA 470 Kepler Vulkan path: what was measured, and what was wrong

Date: 2026-12-10; **corrected 2026-12-11**
Host: `amdsrv`, `192.168.4.5`, Ubuntu 24.04.2, kernel `6.8.0-58-generic`, bare metal.
Card: GeForce GTX 770, GK104, compute capability 3.0 (sm_30), driver 470.256.02.
Control: AMD Radeon R7 Graphics (Kaveri, gfx7), RADV, Mesa 25.2.8.

## Correction (2026-12-11): the "dropped dispatch" finding was a probe artifact

**The earlier claim in this document — that the NVIDIA 470 Vulkan driver
silently drops compute dispatches on Kepler — was wrong, and is withdrawn.**

The cause was in the probes, not the driver. Both `coherency.c` and
`execprobe.c` created **one fence**, reused it for every iteration, and never
reset it. Vulkan requires the fence passed to `vkQueueSubmit` to be
*unsignaled*; after the first iteration the fence was permanently signaled, so
`vkWaitForFences` returned immediately and the host readback raced the
dispatch. `coherency.c` also never checked the `vkQueueSubmit` or
`vkWaitForFences` results, and never incremented its `dev_to_host` counter,
so a readback that happened too early was indistinguishable from a dropped
dispatch.

Both probes now reset the fence before every submit
(`vkResetFences`) and check the submit and wait results. `execprobe` counts a
failed submit or wait as a failed iteration. `coherency` distinguishes an
ambiguous case -- successful submit and wait, but neither GPU-written value
visible -- from a device-to-host visibility failure. The probe has no
independent execution signal, so it cannot prove whether that ambiguous
dispatch ran. Re-measured on the same host, same card, same driver:

```
NVIDIA 470 / GTX 770, coherency (10 cycles):
  iter  0: submit=0x0 wait=0x0 v[0]=12345678 v[1]=12345679 v[2]=a5a5a5a5 -> correct
  ...
  iter  9: submit=0x0 wait=0x0 v[0]=12345678 v[1]=12345679 v[2]=a5a5a5a5 -> correct

correct=10 ambiguous=0 host_to_dev_broken=0 dev_to_host_broken=0
         submit_failed=0 wait_failed=0

NVIDIA 470 / GTX 770, execprobe (10 dispatch+readback cycles):
  iter  0:     2.98 ms submit=0x0 fence=0  result=correct
  iter  1:     0.31 ms submit=0x0 fence=0  result=correct
  ...
  GPU compute correct on this device
```

**The 470 driver's simple Vulkan compute path is correct and fast on this
card** — 10/10 in both probes, 0.03-0.30 ms per dispatch after warm-up, with
no submit or wait failures.

## What is still observed

Withdrawing the dispatch claim does **not** withdraw every observation in this
investigation. These stand, and they are separate from the probe:

| Observation | Status |
|---|---|
| ZONOS3's ZAC decode **segfaults** on the 470 driver, with `dmesg` showing a segfault in `libc` / `libGLX_nvidia` during the decode | **Still observed** (app-level, with kernel log evidence). It is a crash in a different code path from the simple storage-buffer dispatch the probes exercise, so the corrected probes neither confirm nor refute it. |
| Timeline-semaphore submit fails with `VK_ERROR_DEVICE_LOST`, and the driver's cleanup path can deadlock the host | **Still observed**, with the host wedge recorded in `INCIDENT-amdsrv-2026-12-09-nvidia-deadlock.md`. |
| PTX JIT ceiling: ISA <= 7.4 accepted, >= 7.5 rejected | **Still observed.** `ptxas` can target sm_30 only up to the CUDA 10.2 toolkit, so sm_30 SASS generation is capped at 10.2 regardless of driver. |
| CUDA sm_30 (cubin and PTX JIT) and OpenCL 3.0 on the same card | **Correct**, bit-exact. |
| ZONOS3 decode time on the 770 **under NVK/nouveau**: flat 31.7 s | **Still observed** — this figure is *NVK's*, not the proprietary driver's. |
| ZONOS3 decode time on the AMD Kaveri / RADV: flat 1.71-2.09 s | **Still observed.** |

## What is now unexplained

The **proprietary** driver's ZONOS3 behaviour is still unexplained. The
earlier account — "the driver drops dispatches, so the decode produces wrong
results and the process eventually segfaults" — extrapolated from the
now-invalid simple-path evidence and is no longer supported. The segfault
remains real, but its mechanism remains unknown. The corrected simple probes
do not exercise the separate ZONOS3 decode path, so a dropped dispatch there
is neither proven nor ruled out.

The open question is what the ZAC decode path does differently from the
probes' path: more Vulkan features, a different synchronisation pattern,
larger allocations, or a driver bug in a path the probes do not exercise.
Re-measuring ZONOS3 against the proprietary driver would need the same care
as the probes, because **the 470 driver's close path is known to deadlock the
host** and that path is exercised when the process exits (see
`INCIDENT-amdsrv-2026-12-09-nvidia-deadlock.md`). Every run must be
time-bounded and must avoid the timeline-semaphore path.

## Recommendation

**Do not use the NVIDIA proprietary Vulkan path on this card** — still the
right advice, but for a narrower reason: it segfaults the ZONOS3 server, and
its timeline-semaphore path can wedge the host.

| | Kaveri / RADV | GTX 770 / NVIDIA 470 |
|---|---|---|
| Vulkan | 1.3, conformant, results correct | simple compute correct; the ZAC decode path segfaults |
| ZONOS3 decode | 2.06 s, flat, stable | segfaults (unexplained) |
| OpenCL | 3.0 via Rusticl, bit-exact | 3.0 via NVIDIA, bit-exact |
| CUDA | n/a | sm_30 works, bit-exact |

Keep the NVIDIA driver for **CUDA only** (sm_30 works correctly, measured),
and use the Kaveri for Vulkan.

**NVK** (Mesa's open-source NVIDIA Vulkan driver) supports Kepler and is
Vulkan 1.2 conformant as of Mesa 25.2, and **nouveau** supports manual
reclocking on Kepler, which the proprietary driver does not expose usefully.
That is a configuration change, not new driver code.

For the clean-room driver project, the case is now narrower and more precise.
The earlier argument — "the proprietary driver's Vulkan compute is wrong" —
**does not hold**. What remains is:

- the PTX ISA 7.4 ceiling, which a driver owning its own JIT lifts;
- the **function-pointer 470 HAL**, whose per-chip bodies are REA-able from the
  470 oracle but are not published as source (the 470 `.run` ships the kernel
  interface and the UVM, not `resman`);
- the per-chip **falcon/PMU firmware**. The `linux-firmware` distribution
  supplies candidate images in the standard `/lib/firmware/nvidia/gk20a`
  directory, and the Linux firmware loader is therefore a candidate route for a
  clean-room driver. **Compatibility remains unresolved**: the inventory does
  not establish which images the Kepler HAL consumes, in what order, or whether
  these exact images are compatible with the recovered 470 HAL. The
  proprietary 470 stack does not consume these files and instead carries its
  own encrypted netlists.

Those are concrete, bounded targets. "The proprietary driver drops work" is
not one of them.

## Reproduction

Probes in `analysis/closed-driver-470/probes/`:

```sh
# Run from the repository root. The probes read the shaders from /tmp,
# at these exact paths.
cd analysis/closed-driver-470
glslangValidator -V probes/marker.comp -o /tmp/marker.spv
glslangValidator -V probes/probe.comp  -o /tmp/probe.spv

gcc -O2 -o /tmp/coherency  probes/coherency.c -lvulkan -ldl
gcc -O2 -o /tmp/execprobe probes/execprobe.c -lvulkan -ldl

# NVIDIA 470 / GTX 770
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/nvidia_icd.json \
  /tmp/coherency 0x10de 0x1184 10      # expect 10/10 correct
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/nvidia_icd.json \
  /tmp/execprobe 0x10de 0x1184 10       # expect "GPU compute correct on this device"

# Control: AMD Kaveri / RADV
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/radeon_icd.json \
  /tmp/coherency 0x1002 0x1313 10
```

`coherency.c` and `marker.comp` are the pair that classifies a failure;
`execprobe.c` is the simpler correctness check. Both reset the fence and
check the submit and wait results. A successful submit and wait with no
GPU-written value visible is reported as **ambiguous**, not as proof that the
dispatch was dropped.
