#!/usr/bin/env python3
"""Exercise the downloaded manager and both installed entry points without a checkout."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from check_preview_install import EXAMPLE, V1, V2, load_json, validate_contract


def single_tool_fixture(package):
    """Model an existing v1 installation, never a separately built or published release."""
    manifest = load_json((package / 'manifest.json').read_bytes())
    if manifest['schema'] != V2:
        raise ValueError('lifecycle requires a dual-tool candidate')
    manifest.update(schema=V1, source_commit='0' * 40,
                    binary_sha256=manifest['files']['bin/kovenc']['sha256'])
    del manifest['driver_host'], manifest['binaries'], manifest['build_argv'][6:8]
    del manifest['files']['bin/koven'], manifest['files']['provenance/build.json']
    legacy = package.with_name(f"{manifest['source_commit']}-{manifest['target']}")
    legacy.mkdir()
    for name in manifest['files']:
        target = legacy / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(package / name, target)
    (legacy / 'manifest.json').write_text(json.dumps(manifest))
    return legacy


def run_example(current, work, evidence, label, *, mixed=False):
    project = current / EXAMPLE
    row = load_json((project / 'contract.json').read_bytes())
    validate_contract(row)
    case = row['cases'][2]
    environment = dict(os.environ)
    command = [current / 'bin/kovenc', 'build']
    if mixed:
        # PATH finds koven through current but points kovenc at an unrelated installation.
        foreign = work / 'kovenc'
        foreign.write_text('#!/bin/sh\necho "foreign kovenc" >&2\ntouch "$0.called"\nexit 91\n')
        foreign.chmod(0o755)
        environment['PATH'] = os.pathsep.join([str(work), str(current / 'bin'), environment['PATH']])
        command = ['koven', 'build', '--offline']
    program = work / label
    subprocess.run([*command, '--project', 'project.toml', '--entry', row['entry'], '-o', program],
                   cwd=project, env=environment, timeout=120, check=True)
    if mixed and (work / 'kovenc.called').exists():
        raise ValueError('driver attempted to run foreign kovenc')
    result = subprocess.run([program, *case['args']], capture_output=True, timeout=120, check=True)
    for stream in ('stdout', 'stderr'):
        data = getattr(result, stream)
        (evidence / f'{label}.{stream}').write_bytes(data)
        if data != case['artifact'][stream].encode():
            raise ValueError(f'{label}.{stream} differs from the parameter-report contract')


def exercise(archive, checksum, evidence, work):
    root = evidence / 'managed 中文'
    if root.exists() or root.is_symlink():
        raise ValueError('lifecycle requires a fresh managed root')
    current = root / 'current'
    manager = Path(__file__).with_name('preview_manager.py')

    def manage(*args, rejection=None, record=None):
        result = subprocess.run([sys.executable, '-B', manager, '--root', root, *args],
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE if rejection else None,
                                timeout=600, check=False)
        if rejection:
            if result.returncode != 1 or rejection not in result.stderr:
                raise ValueError(f'expected manager rejection: {args}: {result.stderr}')
            return
        result.check_returncode()
        if record:
            (evidence / f'managed.list.{record}.json').write_bytes(result.stdout)
        output = load_json(result.stdout)
        if 'cleanup_warning' in output:
            raise ValueError(output['cleanup_warning'])
        return output

    version = manage('install', '--archive', archive, '--sha256', checksum)['id']
    package = root / 'versions' / version
    sentinel = root / '用户 文件.txt'
    sentinel.write_bytes(b'user data')
    manage('use', version)
    if manage('list', record='before')['current'] != version:
        raise ValueError('candidate not active')
    run_example(current, work, evidence, 'managed')

    legacy = single_tool_fixture(package)
    manage('use', legacy.name)
    invalid = work / 'invalid.sha256'
    invalid.write_text('corrupt\n')
    manage('install', '--archive', archive, '--sha256', invalid, rejection=b'archive SHA256')
    if current.resolve(strict=True) != legacy:
        raise ValueError('failed installation changed the active version')
    driver = package / 'bin/koven'
    driver.chmod(0o644)
    manage('use', version, rejection=b'installed file changed: bin/koven')
    if current.resolve(strict=True) != legacy:
        raise ValueError('failed activation changed the active version')
    driver.chmod(0o755)
    manage('use', version)
    if current.resolve(strict=True) != package:
        raise ValueError('candidate did not replace the single-tool fixture')
    run_example(current, work, evidence, 'managed.driver', mixed=True)

    manage('use', legacy.name)
    manage('uninstall', version)
    if (manage('list', record='rollback')['current'] != legacy.name or package.exists()
            or package.is_symlink() or (current / 'bin/koven').exists()):
        raise ValueError('uninstall did not leave the single-tool fixture active')
    # Recheck the full retained file inventory after the other version was removed.
    manage('use', legacy.name)
    run_example(current, work, evidence, 'managed.rollback')
    manage('deactivate')
    manage('uninstall', legacy.name)
    if (manage('list', record='after') != {'current': None, 'versions': []}
            or current.exists() or current.is_symlink() or sentinel.is_symlink()
            or sentinel.read_bytes() != b'user data'):
        raise ValueError('uninstall did not preserve the user file or clear the installation')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('archive', 'sha256', 'evidence'):
        parser.add_argument('--' + name, required=True, type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='preview-lifecycle-') as directory:
        exercise(args.archive, args.sha256, args.evidence.resolve(), Path(directory))
