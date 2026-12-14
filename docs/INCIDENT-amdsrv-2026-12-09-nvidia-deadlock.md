# Incident 2: amdsrv NVIDIA 470 driver deadlock during the ggml patch test

Date: 2026-12-09 (second incident on this host; see `INCIDENT-amdsrv-2026-12-09.md`
for the first).
Host: `amdsrv`, `192.168.4.5`, Ubuntu 24.04.2, kernel `6.8.0-58-generic`, bare metal.

## Summary

The ggml timeline-semaphore patch was applied and built cleanly. Testing it on
the GTX 770 deadlocked the **NVIDIA 470 kernel driver** in a way that cannot be
recovered from userspace: the driver's own `nv_queue` kthread was blocked on a
mutex, with a spinlock acquisition immediately above it in the stack. The trace
does **not** establish that `nv_queue` still owned that spinlock while it
blocked, and every other task that touched the driver piled up behind it in D
state.

This is a **driver bug, not a ggml bug**: the patch is what was being tested, and
the deadlock is inside `nvidia.ko`, in `os_acquire_mutex` under `rm_execute_work_item`.

## Evidence

`dmesg` shows the driver's own kthread blocked in mutex acquisition; its
ownership of the mutex and of the uncertain spinlock is not established:

```
INFO: task nv_queue:2466 blocked for more than 245 seconds.
  <TASK>
  __schedule+0x27c/0x6b0
  schedule+0x33/0x110
  schedule_timeout+0x157/0x170
  ___down_common+0xfd/0x160
  __down_common+0x22/0xd0
  down+0x54/0x80
  os_acquire_mutex+0x3c/0x70 [nvidia]
  _nv035359rm+0xc/0x30 [nvidia]
  ? _nv035351rm+0x15/0x20 [nvidia]
  ? _nv036195rm+0x18d/0x1c0 [nvidia]
  ? _raw_spin_lock_irqsave+0xe/0x20      <-- spinlock held here
  ? _nv041010rm+0x60/0x280 [nvidia]
  ? rm_execute_work_item+0x56/0x120 [nvidia]
  ? os_execute_work_item+0x4a/0x70 [nvidia]
  ? _main_loop+0x7f/0x140 [nvidia]
  ? kthread+0xef/0x120
```

**Hypothesis: a lock-order inversion.** The `nv_queue` stack shows a raw
spinlock acquisition (`_raw_spin_lock_irqsave`) immediately above a
semaphore/mutex wait (`os_acquire_mutex` -> `down`), while every other caller of
the same mutex blocks behind it:

```
INFO: task zonos3-server:488212 blocked for more than 122 seconds.
  os_acquire_mutex+0x3c/0x70 [nvidia]
  ... rm_cleanup_file_private -> nvidia_close_callback -> nvidia_close
  ... rm_ioctl -> nvidia_ioctl -> nvidia_frontend_unlocked_ioctl
```

Note the second stack: it is in `nvidia_close`, i.e. **closing** the device
triggers the deadlock. The 470 driver cannot complete a close once the work
queue is stuck.

**What the stack does and does not establish.** It shows `nv_queue` blocked in
`down` and shows other threads blocked behind the same mutex, and it shows a
spinlock acquisition immediately above the block. It does **not** show that
the blocked thread still *holds* that spinlock -- the spinlock frame is
marked uncertain -- and it does not establish a reverse lock order from
another thread. So the inversion is the most plausible reading of the trace,
not a proven one: a definitive diagnosis needs evidence of lock ownership and
of the acquisition order on both sides.

State after the deadlock:

```
$ ps -eo pid,stat,comm | awk '$2 ~ /D/'
  2466 D    nv_queue
467767 D    zonos3-server
488212 Ds   zonos3-server
509900 D    nvidia-smi
```

All four are in **D state** (uninterruptible sleep). They cannot be killed by a
signal. `nvidia-smi` itself hangs, and `vulkaninfo` hangs too, because the NVIDIA
ICD's device open blocks on the same mutex. The host becomes unreachable for any
work that touches the NVIDIA GPU, and `nvidia-smi`/NVML calls hang rather than
fail.

This is the same failure class the repository's `AGENTS.md` describes for
`geodd03` on 2026-11-18/19: "the original `nvidia` driver then failed its next
first open and crashed in its own cleanup path" and "Never reset a GPU through
sysfs".

## Trigger

The sequence that produced it:

1. `run-remote.sh` with `ZONOS3_VK_DEVICE=0` started the server on the GTX 770.
2. The server's **first** action on the NVIDIA device is the patched probe: create
   a timeline semaphore, submit a command buffer signalling it, then
   `vkWaitSemaphores`.
3. That submit fails with `VK_ERROR_DEVICE_LOST` (already established: the
   NVIDIA 470 Kepler Vulkan timeline-semaphore implementation is broken).
4. The probe then calls `vkWaitSemaphores`, which blocks for ~2 s and returns
   `-4`.
5. The device is now in a failed state, and the driver's cleanup/close path
   deadlocks on the mutex.

**The probe is still the trigger**, even though the patch was supposed to prevent
the broken path from being used. The patch correctly detects the failure and
falls back, but detection happens *after* the broken submit has already been
issued, and that submit is what poisons the driver's state.

## Correction to the approach

A runtime probe that *uses* the broken feature cannot work: the probe itself
triggers the fault. The capability has to be established **without** performing
the operation that fails.

Options, in order of preference:

1. **Exclude proprietary NVIDIA 470 by driver identity before any capability
   or entry-point check.** This exclusion is mandatory for NVIDIA 470: the
   driver exposes `vkWaitSemaphores`, so an entry-point-only gate selects the
   timeline path and a later submit can reproduce the device loss and
   close-path deadlock. The identity check must therefore happen first and
   must stop the NVIDIA 470 path before any timeline submit or wait.
   - PCI vendor and device ID select the physical card, but do not identify
     the driver: the same GTX 770 also runs NVK. Use the driver's self-reported
     identity and version instead -- for example
     `VkPhysicalDeviceDriverProperties.driverName`, `driverInfo`, and
     `VkPhysicalDeviceProperties.driverVersion` obtained through
     `vkGetPhysicalDeviceProperties2`.
2. **Only after the identity exclusion, use non-behavioural capability
   checks for other drivers.** Use `vkGetPhysicalDeviceFeatures2` with a
   chained `VkPhysicalDeviceTimelineSemaphoreFeatures` and inspect its
   `timelineSemaphore` member. Also check the presence of the device-level
   entry points. No submit, no wait, no behavioural probe.
   - **These checks are not sufficient on their own.** On the NVIDIA 470
     driver both checks *pass*: it reports `timelineSemaphore=true` from
     `VkPhysicalDeviceTimelineSemaphoreFeatures` and it does export the
     device-level entry points. A gate built only from those two would admit
     this very driver. The identity exclusion in option 1 is therefore not
     optional for NVIDIA 470; it must precede the capability and entry-point
     checks.
3. **Do not issue a behavioural probe on the production host.** A scratch
   queue does not make the broken submit safe, and a fenced timeout only
   bounds the observer's wait; it neither cancels the submission nor unblocks
   the queue. The submit itself is the poisoning step, and the driver
   deadlocks on *close*, not on the wait.

**Conclusion: options 1 and 2, in that order, are the right fix.** The NVIDIA
470 Kepler driver must be treated as "timeline semaphores unusable" without
ever issuing a timeline submit. The decision must therefore start with
non-behavioural driver identity and version metadata; capability and
entry-point information may be consulted only after that exclusion. On this
driver the capability information alone is not enough -- it reports
`timelineSemaphore=true` and exports the entry points -- so the driver must be
excluded by identity before those checks are consulted, and it must never
reach a timeline submit or wait.

Additional consideration for the NVIDIA case specifically: even with a correct
gate, the 470 driver's `nvidia_close` path can deadlock, so any NVIDIA Vulkan
usage on this box carries the risk of wedging the host. On this host the NVIDIA
GPU is **not needed** — the AMD Kaveri provides RADV Vulkan 1.3 and Rusticl
OpenCL 3.0 and runs ZONOS3 faster than realtime.

## Recommended state for this host

- **Use the AMD Kaveri for Vulkan.** It works, it is faster, and it does not
  involve the closed NVIDIA driver.
- **Keep the NVIDIA driver for CUDA only** (sm_30 works, measured) and do not
  run Vulkan workloads on the GTX 770 with the 470 driver.
- If the NVIDIA Vulkan path is wanted later, it needs the *clean-room driver*,
  not the closed one. That is the argument for the Kepler target in
  `KEPLER_KAVERI_PLAN.md`: an open implementation owns its own semaphore and
  wait handling, and would not inherit this deadlock.

## Recovery

The driver deadlock is not recoverable from userspace: the lock owner is in D
state and cannot be signalled. The host needs a reboot to clear it. The AMD side
(`amdgpu`) is unaffected, because the deadlock is confined to `nvidia.ko`.

## Prevention

- A capability gate must never *exercise* the capability it is gating.
- Any test that touches a closed driver must assume the driver can deadlock and
  that a failure may be unrecoverable; run it on a host whose failure you can
  absorb, and never as the last action before leaving a machine unattended.
