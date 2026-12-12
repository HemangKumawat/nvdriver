#!/usr/bin/env python3
"""Compare real R620 C layouts and HS HAL register traces with compiled Rust.
Only mock register access and CPU execution. No driver or GPU activity.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--nvidia', type=Path, required=True)
    ap.add_argument('--output', type=Path, required=True)
    args = ap.parse_args()
    root = Path(__file__).resolve().parent.parent
    ref = args.nvidia.resolve()
    if not re.search(r'^NVIDIA_VERSION\s*[:]?=\s*620\.85\.02\s*$', (ref/'version.mk').read_text(), re.M):
        raise ValueError('Requires NVIDIA 620.85.02')
    source = ref/'src/nvidia/src/kernel/gpu/gsp/arch/ampere/kernel_gsp_falcon_ga102.c'
    text = source.read_text()
    bodies = []
    for name, ret in [('s_dmaTransfer_GA102','static NV_STATUS'),
                       ('_kgspSetupPkcParams','static void'),
                       ('kgspLoadAndExecuteHsBinary_GA102','NV_STATUS')]:
        match = re.search(r'\n'+name+r'\s*\(', text)
        if not match:
            raise ValueError(name)
        begin = text.index('{', match.start())
        depth = 1; end = begin+1
        while depth:
            depth += (text[end] == '{') - (text[end] == '}')
            end += 1
        bodies.append(ret + text[match.start():end])
    fixture = root/'tools/gmcapi_event_fixture.c'
    with tempfile.TemporaryDirectory(prefix='gmc-event-') as tmp:
        temp=Path(tmp)
        (temp/'vendor_event_bodies.inc').write_text('\n'.join(bodies))
        includes = [temp,*[ref/p for p in ['src/common/sdk/nvidia/inc','src/common/inc',
            'src/nvidia/arch/nvalloc/common/inc','src/common/inc/swref/published/ampere/ga102']]]
        compile_command=['gcc','-std=c11','-Wall','-Wextra','-Werror','-Wno-unused-parameter',
            '-MD','-MF',str(temp/'oracle.d'),
            *[f'-I{p}' for p in includes],str(fixture),'-o',str(temp/'oracle')]
        subprocess.run(compile_command,check=True)
        dependencies=[Path(p) for p in (temp/'oracle.d').read_text().replace('\\\n',' ').split(':',1)[1].split()]
        dependency_hashes=[dict(path=str(p),sha256=hashlib.sha256(p.read_bytes()).hexdigest())
                           for p in sorted(set(dependencies))]
        vendor=json.loads(subprocess.check_output([str(temp/'oracle')],text=True))
    inp='\n'.join([vendor['generic_hex'],*[h['hex'] for h in vendor['hs']]])+'\n'
    rust_command=['cargo','run','--offline','--quiet','-p','nv-rs-core','--example','gmcapi_event_probe']
    proc=subprocess.run(rust_command,
                        cwd=root,input=inp,text=True,capture_output=True)
    if proc.returncode:
        raise RuntimeError(proc.stderr)
    rows=proc.stdout.splitlines()
    checks={'generic_layout_and_aperture': rows[0]=='84 7 6',
            'untagged_hs_trace': json.loads(rows[1])==vendor['hs'][0]['trace'],
            'tagged_hs_trace': json.loads(rows[2])==vendor['hs'][1]['trace']}
    files=[source,fixture,Path(__file__).resolve(),root/'src/nvidia/src/gpu/gmcapi_boot.rs',
           root/'src/nvidia/src/gpu/gsp_gmc.rs',root/'src/nvidia/src/gpu/gsp_rpc.rs',
           root/'src/nvidia/examples/gmcapi_event_probe.rs',ref/'src/nvidia/arch/nvalloc/common/inc/rmgspseq.h',
           ref/'src/nvidia/arch/nvalloc/common/inc/rmflcnbl.h']
    receipt=dict(passed=all(checks.values()),checks=checks,reference=vendor,
        source_version='620.85.02',extracted_functions=[b.split('(')[0].strip() for b in bodies],
        compile_command=compile_command,rust_command=rust_command,dependencies=dependency_hashes,
        compiler=subprocess.check_output(['gcc','--version'],text=True).splitlines()[0],
        rust_output=proc.stdout,
        sources=[dict(path=str(p),sha256=hashlib.sha256(p.read_bytes()).hexdigest()) for p in files],
        scope='Actual NVIDIA HS setup/DMA bodies with mock MMIO and successful wait/reset/resume stubs, compared with compiled Rust; payload ABI and DMA/PKC/boot-vector writes only. Not hardware, timing, reset or resume qualification.')
    args.output.write_text(json.dumps(receipt,indent=2)+'\n')
    if not receipt['passed']:
        raise ValueError(f'Oracle mismatch: {checks}')
    print('NVIDIA generic payload and both HS DMA/PKC traces match compiled Rust')


if __name__=='__main__':
    main()
