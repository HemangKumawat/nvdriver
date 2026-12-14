# Vulkan/OpenCL/CUDA probes used against the NVIDIA 470 Kepler driver

Standalone probes written to characterise the GeForce GTX 770 (GK104, sm_30) under
the NVIDIA 470.256.02 driver and the AMD Kaveri iGPU under RADV. Each one selects
its device by PCI vendor/device id, so the same binary runs against either ICD.

See `../BRIEF.md` for the oracle context and `../../../docs/KEPLER_VULKAN_ROOTCAUSE.md`
for the findings, and `../../../docs/INCIDENT-amdsrv-2026-12-09.md` for the incident
these probes caused.

## Safety rules for these probes

**Every wait that can be blocked by unsatisfied prerequisites must be fenced
and time-bounded.** `vkQueueWaitIdle` and `vkDeviceWaitIdle` take no timeout
parameter and are unbounded; they are safe only after work that has no
unsatisfiable semaphore dependency.

Never issue a submission that waits on a semaphore which is never signalled.
That submission can never retire: the driver keeps the channel outstanding,
the GPU stays in P0 at full clocks (audible fan), and the driver holds
internal locks that other processes block behind. On the NVIDIA 470 Kepler
driver this took the whole host down. A fence timeout bounds only the
observer's wait; it neither cancels the submission nor unblocks the queue.
`semtest.c` section C is therefore disabled by default and must only be
enabled on an isolated sacrificial host.

Probes against a closed driver should be treated as potentially destabilising:
run the smallest test that answers the question, and prefer a bounded wait.

## The probes

| File | What it establishes |
|---|---|
| `coherency.c` + `marker.comp` | Classifies a Vulkan compute iteration as correct, host→device broken, device→host broken, or ambiguous. A successful submit and wait with neither GPU-written value visible is ambiguous: the dispatch may not have run, or device-to-host visibility may have failed. |
| `execprobe.c` | Simpler correctness check: N dispatch+readback cycles, each compared against expected values. A failed submit, failed fence wait, or wrong output makes the iteration fail. |
| `vkprobe.c` | Compute pipeline: create device, allocate, bind, dispatch, read back, verify bit-exact. Proves the pipeline *construction* is healthy. Also times repeated submit+wait cycles to detect per-submission state accumulation. |
| `semtest.c` | Semaphore path matrix: plain submit, binary-semaphore signal, binary-semaphore wait, timeline-signal submit, timeline wait. Isolates which path the driver mishandles. |
| `tlsprobe.c` | Timeline-semaphore stages timed separately: host signal, counter read, submit-with-signal, queue idle, counter read, wait. Shows exactly which stage fails and how long the failure takes. |
| `tlscheck.c` | Which timeline entry points each ICD exposes at device level. This is what makes ggml pick different code paths per driver. |
| `capcheck.c` | Reports the feature bit, the advertised extension and the device-level entry points per device: the inputs to a capability gate. |
| `drvident.c` | Reports the driver's self-reported identity (`driverName`, `driverInfo`): the only non-behavioural way to tell the broken NVIDIA 470 implementation from a working one. |
| `semprops.c` | Compares timeline vs binary semaphore creation and host-side timeline signalling between drivers, without issuing a submit. Shows NVIDIA's host-side timeline signal *works*, so only the submit side is broken. |
| `perfprobe.c` | Times single and batched dispatches plus buffer copies: shows the per-operation cost is flat. |
| `allocprobe.c` | Times repeated allocate+free of a device-local buffer: shows no allocation growth. |
| `pipeprobe.c` | Times repeated pipeline compile+destroy: shows pipeline compilation does not get slower. |
| `clprobe.c` | OpenCL vector-add over every platform: verifies compute actually executes, not merely enumerates. |
| `sm30driver.c` | CUDA Driver API: loads either a prebuilt `sm_30` cubin or PTX that the driver JITs at runtime, then executes and verifies. Establishes the CUDA support envelope without involving CUDA 10.2's frontend. |
| `probe.comp` | GLSL source for the compute probe. The buffer's first word is the stable element count; the N output words follow it, so no invocation can race on the loop bound. Compile with `glslangValidator -V probe.comp -o /tmp/probe.spv`; hand-written SPIR-V is easy to get malformed. |
| `marker.comp` | GLSL source for the coherency probe. Compile with `glslangValidator -V marker.comp -o /tmp/marker.spv`. |
| `vadd.ptx` | Hand-written sm_30 PTX kernel, used to bracket the driver's PTX JIT acceptance ceiling. |

## Building

```sh
gcc -O2 -o vkprobe  vkprobe.c  -ldl          # also: semtest, tlsprobe, tlscheck
gcc -O2 -o clprobe clprobe.c -lOpenCL
gcc -O2 -o sm30driver sm30driver.c \
    -I/usr/local/cuda-10.2/include \
    -I/usr/local/cuda-10.2/targets/x86_64-linux/include \
    -lcuda -L/usr/lib/x86_64-linux-gnu
# The probes read the shaders from /tmp, at these exact paths.
glslangValidator -V marker.comp -o /tmp/marker.spv
glslangValidator -V probe.comp  -o /tmp/probe.spv
```

`vkprobe`, `semtest`, `tlsprobe` and `tlscheck` resolve Vulkan entry points
through `dlsym` rather than linking the prototypes, so they work against any
ICD without recompiling. Two traps worth knowing: the Vulkan headers redefine
`NULL` as `((void *)0)`, which breaks `vkGetInstanceProcAddr`'s signature unless
you cast explicitly; and instance-level commands must be resolved *after*
`vkCreateInstance` (a NULL instance yields NULL for them, and calling the NULL
pointer is an immediate segfault that looks like a driver crash).

## Results on the target host

| Probe | NVIDIA 470 / GTX 770 | RADV / Kaveri |
|---|---|---|
| `coherency` 10 cycles | **10/10 correct** | 10/10 correct |
| `execprobe` 10 cycles | **10/10 correct**, 0.03-0.30 ms/dispatch | 10/10 correct |
| `vkprobe` compute | PASS (single cycle) | PASS |
| `vkprobe` 8x submit+wait | flat, ~0.05 ms | flat |
| `perfprobe` dispatch/copy | flat | flat |
| `allocprobe` alloc+free | flat | flat |
| `pipeprobe` compile+destroy | flat | flat |
| `tlscheck` timeline entry points | all present | all missing |
| `semtest` timeline signal submit | **`VK_ERROR_DEVICE_LOST` (-4)** | n/a |
| `tlsprobe` timeline wait | **blocks 1970.60 ms, returns -4** | n/a |
| `clprobe` vector-add | PASS (8 CUs) | PASS (6 CUs) |
| `sm30driver` cubin | PASS | n/a |
| `sm30driver` PTX JIT (ISA <= 7.4) | PASS | n/a |

**Correction (2026-12-11).** An earlier version of this table reported
`coherency` as "4 correct, 6 DISPATCH MISSING" and `execprobe` as
"GPU COMPUTE IS BROKEN (5/8 wrong)". That was an artifact of the probes:
both reused **one fence** across iterations and never reset it, so after the
first iteration the fence was permanently signalled, `vkWaitForFences`
returned immediately, and the host readback raced the dispatch. `coherency.c`
also ignored the submit and wait results and never incremented its
`dev_to_host` counter, so an early readback looked exactly like a dropped
dispatch.

Both probes now reset the fence before every submit
(`vkResetFences`) and check the submit and wait results. `execprobe` counts a
failed submit or wait as a failed iteration. `coherency` reports the
successful-but-invisible case as ambiguous rather than claiming a missing
dispatch. Re-measured on the same host, card and driver, the 470 driver's
simple Vulkan compute path is **correct**: `coherency` 10/10, `execprobe`
10/10 at 0.03-0.30 ms per dispatch.

**Correction (2026-12-13).** The original `probe.comp` used `v[1]` as its
loop bound while invocation 1 also wrote `v[1]`, so a concurrent invocation
could observe the new value and skip work. The shader now keeps the count in
a separate first word and writes only the following output words. That race
could turn a correct dispatch into a false failure; it could not manufacture
a false success. The corrected probe has been compiled and shader-validated,
but has not been re-run on the proprietary NVIDIA host in this session.

**Conclusion: the 470 driver's simple Vulkan compute path is correct on
Kepler**, as are its OpenCL and CUDA paths. What remains wrong on it is the
**ZAC decode path** (which still segfaults; its mechanism is unexplained) and
the **timeline-semaphore path** (which fails with `VK_ERROR_DEVICE_LOST` and
can deadlock the host on close). See
`../../../docs/KEPLER_VULKAN_ROOTCAUSE.md`.
