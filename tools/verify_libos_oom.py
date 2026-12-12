#!/usr/bin/env python3
"""Run native LibOS construction against CPU backing, including every fallible boundary."""
import argparse
from pathlib import Path
import re
from native_method_fixture import run_fixture


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    source = root / 'src/nvidia/kernel/ga10x_gsp.rs'
    fixture = root / 'tests/file-cleanup/libos_oom_fixture.rs'
    text = source.read_text()
    method = re.search(r'^    fn libos_init\([^{}]*\{.*?^    \}', text, re.M | re.S)
    logs = re.search(r'^const LOGS_GMC:.*?^\];', text, re.M | re.S)
    if method is None or logs is None:
        raise RuntimeError('Actual native LibOS method/log table missing')
    extra = re.search(r'^    fn append_oom_report\([^{}]*\{.*?^    \}', text, re.M | re.S)
    queues = re.search(r'^    fn queues_init_gmc\([^{}]*\{.*?^    \}', text, re.M | re.S)
    zero = re.search(r'^    fn alloc_zeroed_boot_into\([^{}]*\{.*?^    \}', text, re.M | re.S)
    if queues is None:
        raise RuntimeError('Actual native queue/RMARGS builder missing')
    # Absence is allowed only to execute the original missing-buffer regression.
    code = logs[0] + '\nimpl Ga10xGsp {\n' + method[0] + '\n' + (extra[0] if extra else '') + '\n' + queues[0] + '\n}\n'
    if zero:
        code += '\nimpl DmaBuf {\n' + zero[0] + '\n}\n'
    return run_fixture(root, fixture, {'libos_oom_production.inc': code},
                       [source, Path(__file__).resolve()], args.output,
                       'Actual native LibOS/queue/RMARGS builder with CPU DMA and queue-register boundary faults. No device or native retirement execution.')



if __name__ == '__main__':
    raise SystemExit(main())
