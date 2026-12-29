"""Run the pinned xsv partition/split integration tests in three isolated modes."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
import tempfile


REV = '2b4cbaa0eecf7b507a612632fe00289b1b358c15'
SUITES = {'test_partition': 8, 'test_split': 10}


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def verify(args):
    # Resolve the actual test executable and its source directory from Cargo.
    with args.cargo_log.open() as stream:
        products = [r for r in map(json.loads, stream)
                    if r.get('executable') and r['package_id'].endswith(('#xsv@0.13.0', '/xsv#0.13.0'))]
    binary, = [r for r in products if r['target']['kind'] == ['bin'] and r['target']['name'] == 'xsv']
    artifact, = [r for r in products if r['target']['kind'] == ['test'] and r['target']['name'] == 'tests']
    exe = Path(artifact['executable'])
    if artifact['package_id'] != binary['package_id']:
        raise ValueError('Cargo outputs have different package identities')
    args.reference = Path(binary['executable']).resolve(strict=True)
    args.tests = exe.resolve(strict=True)
    source = Path(artifact['target']['src_path']).parent.parent
    if Path(binary['target']['src_path']).parent.parent != source:
        raise ValueError('candidate oracle and tests built from different sources')
    git = ['git', '--no-optional-locks', '-C', args.upstream]
    if subprocess.check_output([*git, 'rev-parse', 'HEAD']).decode().strip() != REV:
        raise ValueError('unpaired upstream checkout')
    if subprocess.check_output([*git, 'status', '--porcelain']):
        raise ValueError('dirty upstream checkout')
    for path in subprocess.check_output([*git, 'ls-files', 'Cargo.toml', 'Cargo.lock', 'src']).decode().splitlines():
        if (source/path).read_bytes() != (args.upstream/path).read_bytes():
            raise ValueError('Cargo source mismatch: ' + path)
    names = subprocess.check_output([*git, 'ls-tree', '-r', '--name-only', REV, 'tests']).decode().splitlines()
    deps = exe.with_suffix('.d').read_text().splitlines()[0].split(': ', 1)[1].split()
    if set(names) != {str((source/p).relative_to(source)) for p in deps}:
        raise ValueError('Cargo dep-info differs from pinned test source inventory')
    expected, hashes = {}, {}
    for name in names:
        raw = subprocess.check_output([*git, 'show', f'{REV}:{name}'])
        if raw != (source / name).read_bytes() or raw != (args.upstream / name).read_bytes():
            raise ValueError('test source mismatch: ' + name)
        hashes[name] = hashlib.sha256(raw).hexdigest()
        suite = Path(name).stem
        if suite in SUITES:
            cases = re.findall(r'^#\[test\]\s+fn (\w+)\(', raw.decode(), re.M)
            if len(cases) != SUITES[suite]:
                raise ValueError('unexpected test count: ' + suite)
            expected[suite] = {suite + '::' + case for case in cases}
    if expected.keys() != SUITES.keys():
        raise ValueError('missing test suite')
    return expected, hashes


def run(args, mode, suite, names):
    with tempfile.TemporaryDirectory(prefix=mode + '-', dir=args.output) as tmp:
        root = Path(tmp).resolve()
        test = root / 'tests'
        app = root / 'xsv'
        shutil.copy2(args.tests, test)
        if mode == 'adapted':
            # Keep the real basename xsv so host_io.py selects its xsv branch.
            (root / 'bin').mkdir()
            exe = root / 'bin' / 'xsv'
            shutil.copy2(args.candidate, exe)
            cmd = shlex.join([sys.executable, '-B', str(args.adapter.resolve()), str(exe)])
            app.write_text('#!/bin/sh\nexec ' + cmd + ' "$@"\n')
            app.chmod(0o700)
        else:
            shutil.copy2(args.reference if mode == 'reference' else args.candidate, app)
        proc = subprocess.run([test, suite + '::', '--test-threads=1', '--color=never'],
                              cwd=root, input=b'', capture_output=True, timeout=60)
        log = proc.stdout + proc.stderr
        (args.output / f'{mode}-{suite}.log').write_bytes(log)
        rows = re.findall(r'^test (\w+::\w+) \.\.\. (ok|FAILED)$', log.decode(), re.M)
        if len(rows) != len(names) or {name for name, status in rows} != names:
            raise ValueError(('missing or unexpected test', mode, suite, rows))
        failed = [name for name, status in rows if status == 'FAILED']
        if proc.returncode != (101 if failed else 0):
            raise ValueError(('unexpected harness exit', mode, suite, proc.returncode))
        tree = root / 'xit'
        files = {p.relative_to(tree).as_posix(): digest(p) for p in tree.rglob('*') if p.is_file()}
        if not files:
            raise ValueError('empty test directory')
        passed = len(rows) - len(failed)
        print(mode, suite, passed, '/', len(names), *failed)
        return dict(exit_code=proc.returncode, passed=passed, failed=failed, files=files)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ('candidate', 'upstream', 'cargo_log', 'adapter', 'output'):
        parser.add_argument(key, type=Path)
    args = parser.parse_args()
    args.output.mkdir()
    for key in vars(args):
        setattr(args, key, getattr(args, key).resolve())
    expected, sources = verify(args)
    for key in ('reference', 'tests'):
        (args.output/key).symlink_to(getattr(args, key))
    hashes = {k: digest(getattr(args, k)) for k in ('candidate', 'reference', 'tests', 'adapter')}
    results = {}
    for mode in ('reference', 'native', 'adapted'):
        results[mode] = {}
        for suite, names in expected.items():
            status = run(args, mode, suite, names)
            results[mode][suite] = status
            ref = results['reference'][suite]['files']
            got = status['files']
            status['different_files'] = sorted(k for k in ref.keys() | got.keys() if ref.get(k) != got.get(k))
    receipt = dict(revision=REV, sha256=hashes, tests_sha256=sources, results=results)
    (args.output / 'receipt.json').write_text(json.dumps(receipt, indent=2, sort_keys=True) + '\n')
    for mode, suites in results.items():
        for suite, row in suites.items():
            if not row['failed'] and not row['different_files']:
                continue
            if mode != 'native' or suite != 'test_partition':
                raise ValueError(('unexpected discrepancy', mode, suite))
            check_directory_gap(args.output, row, results['reference'][suite])
    return 0


def check_directory_gap(root, row, ref):
    # Require the exact two upstream failures and six absent outputs.
    folders = ('partition_custom_filename_with_directory', 'partition_into_new_directory')
    expected = {f'{folders[0]}/test-2/{state}/cities.csv' for state in ('TX', 'CA', 'NY')}
    expected.update(f'{folders[1]}/test-3/out/{state}.csv' for state in ('TX', 'CA', 'NY'))
    log = (root/'native-test_partition.log').read_text()
    if (row['failed'] != ['test_partition::'+f for f in folders]
            or set(row['different_files']) != expected
            or set(ref['files']) - set(row['files']) != expected
            or log.count('stderr: error: File.writeText: file or parent directory not found') != 2):
        raise ValueError('native partition failure differs from the known directory gap')
    print("known gap: two native directory cases, six missing outputs")


if __name__ == '__main__':
    sys.exit(main())
