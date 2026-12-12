#!/usr/bin/env python3
"""Actual native R620 event handler with CPU MMIO faults; no device access."""
import argparse
from pathlib import Path
import re
from native_method_fixture import run_fixture


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    source = root/'src/nvidia/kernel/ga10x_gsp.rs'
    text = source.read_text()
    methods = []
    for name in ('checked_gmc_boot', 'gmc_event_checked'):
        match = re.search(r'^    fn '+name+r'\([^{}]*\{.*?^    \}', text, re.M | re.S)
        if match is None:
            raise RuntimeError('Missing production method '+name)
        methods.append(match[0])
    payload = re.search(r'^fn status_payload\([^{}]*\{.*?^\}', text, re.M | re.S)
    dispatch = re.search(r'^    fn gmc_event_gmc\([^{}]*\{.*?^    \}', text, re.M | re.S)
    if payload is None or dispatch is None:
        raise RuntimeError('Missing current transport routing')
    if dispatch[0].index('self.gmc_event_checked(command, size)') > dispatch[0].index('check_gmc_event'):
        raise RuntimeError('Checked route must precede legacy event dispatch')
    code = payload[0]+'\nimpl Ga10xGsp {\n'+'\n'.join(methods)+'\n}\n'
    return run_fixture(root, root/'tests/file-cleanup/gmc_boot_native_fixture.rs',
                       {'gmc_boot_production.inc': code}, [source, Path(__file__).resolve()], args.output,
                       'Actual native checked event selection/handler and compiled core executor with CPU MMIO boundary faults. No driver, native PCI adapter, teardown or hardware qualification.')


if __name__ == '__main__':
    raise SystemExit(main())
