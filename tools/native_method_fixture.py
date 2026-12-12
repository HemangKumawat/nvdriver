"""Compile an extracted native method fixture against Cargo's exact core/ABI artifacts."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile


def run_fixture(root, fixture, includes, inputs, output, scope):
    build_command = ['cargo', 'build', '--offline', '-p', 'nv-rs-core', '--message-format=json']
    build = subprocess.run(build_command, cwd=root, text=True, capture_output=True)
    print(build.stderr, end='')
    build.check_returncode()
    rows = [json.loads(line) for line in build.stdout.splitlines() if line.startswith('{')]
    libs = {}
    for name in ('nv_rs_core', 'nv_rs_abi'):
        found = [Path(f).resolve(strict=True) for row in rows if row.get('reason') == 'compiler-artifact'
                 and row.get('target', {}).get('name') == name
                 for f in row.get('filenames', []) if f.endswith('.rlib')]
        if len(found) != 1:
            raise RuntimeError(f'Expected one exact {name} artifact, got {found}')
        libs[name] = found[0]
    search = sorted({str(p.parent) for lib in libs.values() for p in lib.parent.rglob('*.rlib')})
    with tempfile.TemporaryDirectory(prefix='native-method-') as directory:
        temp = Path(directory)
        for name, content in includes.items():
            if Path(name).name != name:
                raise ValueError('Include must be a local filename')
            (temp/name).write_text(content)
        (temp/fixture.name).write_bytes(fixture.read_bytes())
        compile_command = [os.environ.get('RUSTC', 'rustc'), '--edition=2024', '-Dwarnings',
                           str(temp/fixture.name),
                           *[x for name, lib in libs.items() for x in ('--extern', name+'='+str(lib))],
                           *[x for directory in search for x in ('-L', 'dependency='+directory)],
                           '-o', str(temp/'fixture')]
        subprocess.run(compile_command, check=True)
        run = subprocess.run([str(temp/'fixture')], text=True, capture_output=True)
    result = {'passed': run.returncode == 0, 'exit_code': run.returncode,
              'stdout': run.stdout, 'stderr': run.stderr, 'scope': scope,
              'build_command': build_command, 'compile_command': compile_command,
              'inputs': [{'source_file': str(p), 'sha256': hashlib.sha256(p.read_bytes()).hexdigest()}
                         for p in [*inputs, fixture, Path(__file__).resolve(), *libs.values()]],
              'extracted_includes': {name: hashlib.sha256(text.encode()).hexdigest()
                                    for name, text in includes.items()}}
    output.write_text(json.dumps(result, indent=2)+'\n')
    print(run.stdout, end='')
    print(run.stderr, end='')
    return run.returncode
