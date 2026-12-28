#!/usr/bin/env python3
"""Verify two existing preview install receipts and print a candidate inventory."""

import argparse
import base64
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import shutil
import sys
import tarfile
import tempfile
import unicodedata
from zlib import error as DeflateError

from check_preview_install import (
    DEPENDENCY_PREPARATION_TIMEOUT_SECONDS, EXAMPLE, TARGET_HOSTS, TOOLS, V2, load_json,
    run_driver_case, sha256, verify_archive,
)
from check_tutorial import run_case
from preview_host import (
    DYLD_SYSTEM_PREFIXES, ELF_LIBRARY_ROOTS, check_loader_environment, compare_hosts, dyld_load_paths,
    observed_system_driver, parse_ldd,
)

LANE_TARGETS = {
    'macos': 'aarch64-apple-darwin',
    'linux': 'x86_64-unknown-linux-gnu',
}


def recorded_path(value):
    """Interpret a runner's path as data without touching its filesystem."""
    if not isinstance(value, str):
        raise ValueError('install receipt path must be a string')
    path = PurePosixPath(value)
    if '\0' in value or not path.is_absolute() or '..' in path.parts or path.as_posix() != value:
        raise ValueError('install receipt path must be canonical and absolute')
    return path


def verify_dependency_preparation(records, install, *, required):
    if records == [] and not required:
        return
    if not isinstance(records, list) or len(records) != 1 or not isinstance(records[0], dict):
        raise ValueError('install receipt must contain one dependency preparation command')
    record = records[0]
    if (record.get('argv') != ['bash', str(install / 'tools/install_preview_dependencies.sh')]
            or record.get('cwd') != str(install)):
        raise ValueError('dependency preparation argv or cwd differs from the installed tool')
    timeout = record.get('timeout_seconds')
    if (type(timeout) is not int or timeout != DEPENDENCY_PREPARATION_TIMEOUT_SECONDS
            or 'expected' not in record or record['expected'] is not None):
        raise ValueError('dependency preparation timeout or expected result differs from the installed command contract')
    if (record.get('success') is not True or 'failure' in record or record.get('timed_out') is not False
            or type(record.get('exit')) is not int or record['exit'] != 0):
        raise ValueError('dependency preparation did not complete successfully')


def canonical_ubuntu_library_alias(path):
    # Interpret the measured Ubuntu aliases without following the reviewing host's links.
    if path == PurePosixPath('/lib64/ld-linux-x86-64.so.2'):
        return PurePosixPath('/usr/lib/x86_64-linux-gnu') / path.name
    if path.is_relative_to('/lib'):
        return PurePosixPath('/usr/lib') / path.relative_to('/lib')
    return path


def matches_elf_resolution(loaded, resolved):
    loaded = canonical_ubuntu_library_alias(loaded)
    resolved = canonical_ubuntu_library_alias(resolved)
    return loaded == resolved or (
        loaded.parent == resolved.parent
        and re.fullmatch(re.escape(loaded.name) + r'(\.[0-9]+)+', resolved.name) is not None
    )


def verify_install_loader(result, binary):
    """Replay the recorded loader observation against this consumer's closure."""
    driver = binary.name == 'koven'
    host = result['driver_host' if driver else 'host']
    macos = host['system'] == 'Darwin'
    argv = [str(binary), '--help'] if macos else ['/usr/bin/ldd', str(binary)]
    inspection = result.get('driver_host_inspection' if driver else 'host_inspection')
    commands = inspection.get('commands') if isinstance(inspection, dict) else None
    matching = [
        record for record in commands if isinstance(record, dict) and record.get('argv') == argv
    ] if isinstance(commands, list) else []
    if len(matching) != 1:
        raise ValueError('install receipt must contain one loader observation for the installed compiler')
    record = matching[0]
    if type(record.get('exit')) is not int or record['exit'] != 0 or record.get('timed_out') is not False:
        raise ValueError('installed compiler loader observation did not complete successfully')
    environment = record.get('env')
    if not isinstance(environment, dict):
        raise ValueError('installed compiler loader observation has no recorded environment')
    environment = dict(environment)
    if macos and environment.pop('DYLD_PRINT_LIBRARIES', None) != '1':
        raise ValueError('installed compiler dyld observation did not enable library reporting')
    check_loader_environment(environment)

    stdout = base64.b64decode(record['stdout_base64'], validate=True)
    libraries = host['libraries']
    if not macos:
        loads = parse_ldd(stdout.decode('utf-8'))
        resolved = {row['name']: recorded_path(row['resolved']) for row in libraries}
        if len(resolved) != len(libraries) or loads.keys() != resolved.keys():
            raise ValueError('actual ELF loading closure differs from the install receipt')
        for name, value in loads.items():
            path = recorded_path(value)
            system_library = any(path.parent.is_relative_to(directory) for directory in ELF_LIBRARY_ROOTS)
            interpreter_alias = (name == path.name == 'ld-linux-x86-64.so.2'
                                 and path.parent == PurePosixPath('/lib64'))
            if not (system_library or interpreter_alias):
                raise ValueError(f'ELF dependency path is outside the documented installation: {path}')
            if not matches_elf_resolution(path, resolved[name]):
                raise ValueError(f'ELF dependency path differs from the install receipt: {name}')
        return
    if not stdout.startswith(b'usage: koven ' if driver else b'usage: kovenc'):
        raise ValueError('installed compiler dyld observation did not reach the command boundary')
    stderr = base64.b64decode(record['stderr_base64'], validate=True)
    # Resolve only aliases already recorded by the consumer, never paths on the reviewing host.
    aliases = {row['name']: row['resolved'] for row in libraries}
    paths = dyld_load_paths(stderr.decode('utf-8'))
    loaded = {aliases.get(path, path) for path in paths
              if path != str(binary) and not path.startswith(DYLD_SYSTEM_PREFIXES)}
    if ((not loaded and not observed_system_driver(binary, paths)) or loaded != set(aliases.values())
            or sorted(loaded) != host.get('actual_loaded')):
        raise ValueError('actual dyld loading closure differs from the install receipt')


def verify_install_commands(result, contract, *, require_dependency_preparation=False):
    commands = result.get('commands')
    cases = contract['cases']
    dual = result['manifest']['schema'] == V2
    if not isinstance(commands, list) or len(commands) != len(cases) * 3 + (3 if dual else 0):
        count = 'fifteen' if dual else 'twelve'
        raise ValueError(f'install receipt must contain all {count} commands')
    roots = result.get('project_paths')
    if not isinstance(roots, list) or len(roots) != len(cases):
        raise ValueError('install receipt must contain the four project paths')
    owned = recorded_path(result.get('owned_root'))
    projects = [recorded_path(path) for path in roots]
    install = recorded_path(result.get('install_path'))
    if (len(set(projects)) != len(cases) or any(path.parent != owned for path in projects)
            or install.parent.parent != owned or install.parent in projects):
        raise ValueError('install receipt paths do not describe independent project directories')
    for directory in (install.parent, *projects):
        if ' ' not in directory.name or not any(
            unicodedata.name(character, '').startswith(('CJK UNIFIED IDEOGRAPH-', 'CJK COMPATIBILITY IDEOGRAPH-'))
            for character in directory.name
        ):
            raise ValueError('install and project directory names must each contain Chinese characters and a space')
    sentinel = recorded_path(result['sentinel']['path'])
    if sentinel.parent != owned or sentinel in [install.parent, *projects]:
        raise ValueError('install receipt sentinel must be a sibling of the project and install directories')
    verify_dependency_preparation(result.get('preparation', []), install, required=require_dependency_preparation)
    binary = install / 'bin/kovenc'
    verify_install_loader(result, binary)
    if dual:
        verify_install_loader(result, install / 'bin/koven')

    records = iter(enumerate(commands, start=1))

    def verify(argv, expected, directory):
        number, record = next(records)
        if not isinstance(record, dict) or record.get('argv') != argv or record.get('cwd') != str(directory):
            raise ValueError(f'command {number} argv or cwd differs from the parameter-report contract')
        if (record.get('expected') != expected or record.get('success') is not True
                or 'failure' in record or record.get('timed_out') is not False or type(record.get('exit')) is not int
                or record['exit'] != expected['exit']):
            raise ValueError(f'command {number} did not complete with the expected exit status and oracle')
        environment = record.get('env')
        if not isinstance(environment, dict) or any(not isinstance(value, str) for value in environment.values()):
            raise ValueError(f'command {number} has no valid recorded environment')
        check_loader_environment(environment)
        for stream in ('stdout', 'stderr'):
            oracle = base64.b64encode(expected[stream].encode('utf-8')).decode('ascii')
            if record.get(f'{stream}_base64') != oracle:
                raise ValueError(f'command {number} {stream} bytes differ from the parameter-report contract')

    for case, directory in zip(cases, projects):
        run_case(binary, contract, case, directory, execute=verify)
    if dual:
        run_driver_case(install, contract, projects, verify)
    return len(commands)


def verify_candidate(lane, source_commit, archive, checksum, install_receipt, *, require_dependency_preparation=False):
    # Bind the manifest, contents and digest to the same bytes even if the caller's path changes.
    with tempfile.TemporaryDirectory(prefix='koven-preview-receipt-') as directory:
        snapshot = Path(directory) / archive.name
        shutil.copyfile(archive, snapshot)
        # The install receipt describes the consumer packaged with this archive.
        manifest, contract = verify_archive(snapshot, checksum, bind_local_consumer=False)
        archive_sha = sha256(snapshot)
    if manifest['target'] != LANE_TARGETS[lane]:
        raise ValueError(f'expected {LANE_TARGETS[lane]} target')
    if manifest['source_commit'] != source_commit:
        raise ValueError('candidate source commit differs from the requested commit')

    evidence = install_receipt.read_bytes()
    result = load_json(evidence)
    dual = manifest['schema'] == V2
    schema = 'koven.preview.install.v2' if dual else 'koven.preview.install.v1'
    if (not isinstance(result, dict) or result.get('schema') != schema
            or result.get('archive_sha256') != archive_sha or result.get('manifest') != manifest):
        raise ValueError('install receipt is not bound to the supplied archive')
    if result.get('success') is not True or 'failure' in result or 'host_failure' in result:
        raise ValueError('install receipt does not report successful installation')
    cleanup, sentinel = result.get('cleanup'), result.get('sentinel')
    if not isinstance(cleanup, dict) or cleanup.get('removed') is not True or 'retained_for_failure' in cleanup:
        raise ValueError('install receipt cleanup was not successful')
    if (not isinstance(sentinel, dict) or sentinel.get('unchanged') is not True
            or 'verification_error' in sentinel or not isinstance(sentinel.get('path'), str)):
        raise ValueError('install receipt sentinel was not verified')

    for key in (('host', 'driver_host') if dual else ('host',)):
        consumer = result.get(key)
        if (not isinstance(consumer, dict)
                or (consumer.get('system'), consumer.get('arch')) != TARGET_HOSTS[manifest['target']]
                or not all(isinstance(consumer.get(field), str) and consumer[field]
                           for field in ('os_version', 'llvm_version'))):
            raise ValueError('consumer host identity is missing or differs from the candidate target')
        errors = compare_hosts(manifest[key], consumer, driver=key == 'driver_host')
        if errors:
            raise ValueError('recorded consumer host differs from the candidate host: ' + ', '.join(errors))

    return manifest, {
        'target': manifest['target'],
        'archive': archive.name,
        'archive_sha256': archive_sha,
        'binary_sha256': manifest['files']['bin/kovenc']['sha256'],
        **({'binaries': manifest['binaries']} if dual else {}),
        'tools_sha256': {
            f'tools/{name}': manifest['files'][f'tools/{name}']['sha256']
            for name in TOOLS
        },
        'install_receipt_sha256': hashlib.sha256(evidence).hexdigest(),
        'host': {key: result['host'][key] for key in ('system', 'arch', 'os_version', 'llvm_version')},
        'commands_passed': verify_install_commands(
            result, contract, require_dependency_preparation=require_dependency_preparation,
        ),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source-commit', required=True, help='the expected full source commit')
    parser.add_argument('--require-dependency-preparation', action='store_true',
                        help='require both install receipts to show successful packaged dependency preparation')
    for lane in LANE_TARGETS:
        parser.add_argument(f'--{lane}', nargs=3, metavar=('ARCHIVE', 'CHECKSUM', 'RESULTS'),
                            type=Path, required=True)
    args = parser.parse_args()
    if not re.fullmatch(r'[0-9a-f]{40}', args.source_commit):
        parser.error('--source-commit must be a full lowercase Git commit ID')

    manifests = {}
    candidates = {}
    for lane in LANE_TARGETS:
        try:
            manifests[lane], candidates[lane] = verify_candidate(
                lane, args.source_commit, *getattr(args, lane),
                require_dependency_preparation=args.require_dependency_preparation,
            )
        except (tarfile.TarError, EOFError, DeflateError):
            print(f'preview release: {lane}: invalid preview archive', file=sys.stderr)
            return 1
        except (ValueError, OSError, KeyError, TypeError, AttributeError) as error:
            print(f'preview release: {lane}: {error}', file=sys.stderr)
            return 1
    macos, linux = manifests['macos'], manifests['linux']
    for key in ('schema', 'source_tree', 'lock_sha256'):
        if macos[key] != linux[key]:
            print(f'preview release: candidates differ in {key}', file=sys.stderr)
            return 1
    example_files = [name for name in macos['files'] if name.startswith(f'{EXAMPLE}/')]
    if any(macos['files'][name] != linux['files'][name] for name in example_files):
        print('preview release: candidates contain different parameter-report inputs', file=sys.stderr)
        return 1
    for path, digest in candidates['macos']['tools_sha256'].items():
        if candidates['linux']['tools_sha256'][path] != digest:
            print(f'preview release: candidates differ in packaged tool {path}', file=sys.stderr)
            return 1

    print(json.dumps({
        'schema': 'koven.preview.release-receipt.v1',
        'source_commit': args.source_commit,
        'source_tree': macos['source_tree'],
        'lock_sha256': macos['lock_sha256'],
        'example_sha256': {name: macos['files'][name]['sha256'] for name in example_files},
        'candidates': candidates,
    }, indent=2, sort_keys=True, ensure_ascii=False))
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
