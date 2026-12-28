"""Mock package protocol checks; these do not prove native installation."""
import base64
import copy
import gzip
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest import mock
import zlib

ROOT = Path(__file__).resolve().parents[2]


def module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    loaded = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(loaded)
    return loaded


TUTORIAL = module('tutorial_install_test', ROOT / 'scripts/check_tutorial.py')


class PreviewInstallProtocol(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.work = self.root / 'work parent'
        self.work.mkdir()
        self.sibling = self.work / 'user-sentinel.txt'
        self.sibling.write_bytes(b'user data untouched')
        self.evidence = self.root / 'evidence'
        self.consumer = module('preview_install_test', ROOT / 'scripts/check_preview_install.py')
        self.row, self.sources = next(item for item in TUTORIAL.load_examples()
                                      if item[0]['id'] == 'parameter-report')

    def package(self, mutate=None, extra_members=(), name='candidate.tar.gz'):
        files = {
            'tools/preview_manager.py': ((ROOT / 'scripts/preview_manager.py').read_bytes(), 0o644),
            'bin/kovenc': (b'mock binary', 0o755),
            'README.md': (b'mock documentation', 0o644),
            'licenses/NOTICE': (b'mock licenses', 0o644),
            'tools/check_tutorial.py': ((ROOT / 'scripts/check_tutorial.py').read_bytes(), 0o644),
            'tools/check_preview_install.py': (Path(self.consumer.__file__).read_bytes(), 0o644),
            'tools/preview_host.py': (b'def inspect_host(binary, evidence=None):\n return {"mock": True}\n'
                                      b'def compare_hosts(producer, consumer, **kwargs):\n return []\n', 0o644),
            'tools/install_preview_dependencies.sh': (b'#!/bin/sh\nexit 0\n', 0o755),
            'tools/install_ci_llvm.sh': (b'#!/bin/sh\nexit 0\n', 0o755),
            'examples/parameter-report/contract.json': (json.dumps(self.row).encode(), 0o644),
            'examples/parameter-report/project.toml': (b'schema = "koven.project"\nversion = 1\n', 0o644),
        }
        for path, source in self.sources.items():
            files['examples/parameter-report/' + path] = (source.encode(), 0o644)
        manifest = {'schema': 'koven.preview.v1', 'source_commit': 'a' * 40,
                    'source_tree': 'b' * 40, 'lock_sha256': 'c' * 64,
                    'rustc': 'rustc 1.96.0\nrelease: 1.96.0\nhost: aarch64-apple-darwin',
                    'cargo': 'cargo 1.96.0',
                    'build_argv': ['cargo', 'build', '--locked', '--release', '-p', 'lang-cli',
                                   '--bin', 'kovenc', '--target', 'aarch64-apple-darwin', '--message-format=json'],
                    'binary_sha256': hashlib.sha256(files['bin/kovenc'][0]).hexdigest(),
                    'target': 'aarch64-apple-darwin', 'profile': 'release',
                    'host': {'system': 'Darwin', 'arch': 'arm64'},
                    'files': {path: {'sha256': hashlib.sha256(data).hexdigest(),
                                     'size': len(data), 'mode': mode}
                              for path, (data, mode) in files.items()}}
        if mutate:
            mutate(files, manifest)
        archive = self.root / name
        with tarfile.open(archive, 'w:gz') as tar:
            for path, (data, mode) in {**files, 'manifest.json':
                                      (json.dumps(manifest).encode(), 0o644)}.items():
                info = tarfile.TarInfo('koven-preview/' + path)
                info.size, info.mode = len(data), mode
                tar.addfile(info, io.BytesIO(data))
            for info, data in extra_members:
                tar.addfile(info, io.BytesIO(data) if data is not None else None)
        checksum = self.root / f'{name}.sha256'
        checksum.write_text(hashlib.sha256(archive.read_bytes()).hexdigest() + '  ' + archive.name + '\n')
        return archive, checksum

    def dual_tool_package(self, mutate=None, *, driver=b'mock project driver',
                          prepare=None, name='candidate.tar.gz'):
        def dual(files, manifest):
            if prepare:
                prepare(files, manifest)
            manifest['driver_host'] = manifest['host']
            path, data = 'bin/koven', driver
            files[path] = data, 0o755
            manifest['files'][path] = {'sha256': hashlib.sha256(data).hexdigest(),
                                       'size': len(data), 'mode': 0o755}
            manifest['schema'] = 'koven.preview.v2'
            del manifest['binary_sha256']
            manifest['build_argv'][6:6] = ['--bin', 'koven']
            manifest['binaries'] = {
                name: {'source_commit': manifest['source_commit'], 'target': manifest['target'],
                       'sha256': manifest['files'][name]['sha256']}
                for name in ('bin/koven', 'bin/kovenc')
            }
            build = {key: value for key, value in manifest.items() if key not in ('schema', 'files', 'host', 'driver_host')}
            path, data = 'provenance/build.json', json.dumps(build).encode()
            files[path] = data, 0o644
            manifest['files'][path] = {'sha256': hashlib.sha256(data).hexdigest(),
                                       'size': len(data), 'mode': 0o644}
            if mutate:
                mutate(files, manifest)
        return self.package(dual, name=name)

    def install(self, archive, checksum, **kwargs):
        return self.consumer.check(archive, checksum, self.evidence,
                                   work_parent=self.work, **kwargs)

    def results(self):
        return json.loads((self.evidence / 'results.json').read_text())

    def mock_execute(self, command, **kwargs):
        self.assertFalse(kwargs.get('text', False), 'consumer must compare raw bytes')
        if command[0] == 'bash':
            return subprocess.CompletedProcess(command, 0, b'dependency install log\n', b'')
        if command[1:2] == ['build']:
            expected = self.row['build']
        else:
            argv = command[command.index('--') + 1:] if '--' in command else command[1:]
            case = next(case for case in self.row['cases'] if case['args'] == argv)
            expected = case['run'] if '--' in command else case['artifact']
        return subprocess.CompletedProcess(command, expected['exit'],
                                           expected['stdout'].encode(), expected['stderr'].encode())

    def release_inputs(self, lane, source_commit='a' * 40, manifest_changes=None,
                       edit_example=False, edit_tool=False, *, prepare_dependencies=False, dual=False):
        target, system, arch, os_version = {
            'macos': ('aarch64-apple-darwin', 'Darwin', 'arm64', '14.8.9'),
            'linux': ('x86_64-unknown-linux-gnu', 'Linux', 'x86_64', '24.04'),
        }[lane]
        host = {
            'system': system, 'arch': arch, 'os_version': os_version,
            'llvm_version': '21.1.8',
            'libraries': [{'name': 'libLLVM', 'resolved': '/usr/lib/libLLVM', 'sha256': '1' * 64}],
        }
        if lane == 'macos':
            host['minimum_os'] = '14.0'
            dylib = '/opt/homebrew/Cellar/llvm@21/21.1.8/lib/libLLVM.dylib'
            host['libraries'][0].update(name='/opt/homebrew/opt/llvm@21/lib/libLLVM.dylib', resolved=dylib)
            host['actual_loaded'] = [dylib]
        else:
            host['libraries'][0]['resolved'] = '/usr/lib/libLLVM.21.1.8'
            host['libraries'].append({'name': 'ld-linux-x86-64.so.2',
                                      'resolved': '/usr/lib/x86_64-linux-gnu/ld-linux-x86-64.so.2', 'sha256': '2' * 64})

        def change(files, manifest):
            key = 'tools/preview_host.py'
            stub = (b'import json\n'
                    b'def inspect_host(binary, evidence=None):\n'
                    b' return json.loads((binary.parent.parent / "manifest.json").read_bytes())["host"]\n'
                    b'def compare_hosts(producer, consumer, **kwargs):\n return []\n')
            files[key] = stub, 0o644
            manifest['files'][key].update(sha256=hashlib.sha256(stub).hexdigest(), size=len(stub))
            manifest.update(source_commit=source_commit, host=host, target=target,
                            rustc=f'rustc 1.96.0\nrelease: 1.96.0\nhost: {target}')
            manifest['build_argv'][9] = target
            if manifest_changes:
                manifest.update(manifest_changes)
            if edit_example:
                key = 'examples/parameter-report/src/app/main.ko'
                old, mode = files[key]
                edited = b'// changed sample\n' + old
                files[key] = edited, mode
                manifest['files'][key].update(sha256=hashlib.sha256(edited).hexdigest(), size=len(edited))
            if edit_tool:
                key = 'tools/preview_manager.py'
                old, mode = files[key]
                edited = old + b'\n# Different packaged manager\n'
                files[key] = edited, mode
                manifest['files'][key].update(sha256=hashlib.sha256(edited).hexdigest(), size=len(edited))

        name = f'{lane}-{source_commit[0]}.tar.gz'
        archive, checksum = (self.dual_tool_package(prepare=change, name=name) if dual
                             else self.package(change, name=name))
        self.evidence = self.root / f'{lane}-{source_commit[0]}-evidence'
        # 安装器把宿主环境写进回执；CI 的 setup-python 会注入 LD_LIBRARY_PATH，
        # 这里按发布合同只保留无加载器重定向的环境，避免测试依赖 runner。
        clean = {key: value for key, value in os.environ.items()
                 if not key.startswith(('DYLD_', 'LD_'))}
        with mock.patch.dict(os.environ, clean, clear=True), \
                mock.patch.object(self.consumer.subprocess, 'run', side_effect=self.mock_execute):
            self.assertEqual(self.install(archive, checksum, prepare_dependencies=prepare_dependencies), 0)
        receipt_path = self.evidence / 'results.json'
        result = self.results()
        binary = str(Path(result['install_path']) / 'bin/kovenc')
        if lane == 'macos':
            argv, env = [binary, '--help'], {'DYLD_PRINT_LIBRARIES': '1'}
            stdout, stderr = b'usage: kovenc\n', f'dyld[1]: <id> {dylib}\n'.encode()
        else:
            argv, env = ['/usr/bin/ldd', binary], {}
            stdout = b'\tlibLLVM => /lib/libLLVM (0x1000)\n\t/lib64/ld-linux-x86-64.so.2 (0x2000)\n'
            stderr = b''
        result['host_inspection']['commands'].append({
            'argv': argv, 'env': env, 'exit': 0, 'timed_out': False,
            'stdout_base64': base64.b64encode(stdout).decode(), 'stderr_base64': base64.b64encode(stderr).decode(),
        })
        if dual:
            record = copy.deepcopy(result['host_inspection']['commands'][0])
            driver = str(Path(result['install_path']) / 'bin/koven')
            record['argv'] = [driver, '--help'] if lane == 'macos' else ['/usr/bin/ldd', driver]
            if lane == 'macos':
                record['stdout_base64'] = base64.b64encode(b'usage: koven resolve\n').decode()
            result['driver_host_inspection']['commands'].append(record)
        receipt_path.write_text(json.dumps(result), encoding='utf-8')
        return archive, checksum, receipt_path

    def release_receipt(self, macos, linux, *options):
        script = ROOT / 'scripts/check_preview_release.py'
        return subprocess.run(
            [sys.executable, '-B', str(script), '--source-commit', 'a' * 40, *options,
             '--macos', *(str(path) for path in macos), '--linux', *(str(path) for path in linux)],
            capture_output=True,
        )

    def test_release_receipt_binds_both_candidates_and_actual_install_receipts(self):
        macos, linux = self.release_inputs('macos'), self.release_inputs('linux')
        result = self.release_receipt(macos, linux)
        self.assertEqual(result.returncode, 0, result.stderr.decode())
        receipt = json.loads(result.stdout)
        self.assertEqual(receipt['source_commit'], 'a' * 40)
        for lane, inputs in [('macos', macos), ('linux', linux)]:
            archive, _, raw_receipt = inputs
            candidate = receipt['candidates'][lane]
            self.assertEqual(candidate['archive_sha256'], hashlib.sha256(archive.read_bytes()).hexdigest())
            self.assertEqual(candidate['install_receipt_sha256'], hashlib.sha256(raw_receipt.read_bytes()).hexdigest())
            self.assertEqual(candidate['commands_passed'], 12)
            manifest = json.loads(raw_receipt.read_bytes())['manifest']
            self.assertEqual(candidate['tools_sha256'], {
                f'tools/{name}': manifest['files'][f'tools/{name}']['sha256']
                for name in self.consumer.TOOLS
            })
            self.assertEqual(receipt['example_sha256'], {
                name: manifest['files'][name]['sha256']
                for name in self.consumer.REQUIRED if name.startswith(f'{self.consumer.EXAMPLE}/')
            })
        self.assertEqual(self.release_receipt(macos, linux).stdout, result.stdout)

    def test_dual_release_binds_both_loaders_and_replays_the_driver_commands(self):
        macos, linux = (self.release_inputs(lane, dual=True) for lane in ('macos', 'linux'))
        result = self.release_receipt(macos, linux)
        self.assertEqual(result.returncode, 0, result.stderr.decode())
        receipt = json.loads(result.stdout)
        self.assertEqual(receipt['schema'], 'koven.preview.release-receipt.v1')
        for lane, inputs in [('macos', macos), ('linux', linux)]:
            candidate = receipt['candidates'][lane]
            original = json.loads(inputs[2].read_bytes())
            self.assertEqual(candidate['commands_passed'], 15)
            self.assertEqual(candidate['binaries'], original['manifest']['binaries'])
            self.assertEqual(candidate['binary_sha256'], candidate['binaries']['bin/kovenc']['sha256'])
            for mutate in (lambda r: r.update(schema='koven.preview.install.v1'),
                           lambda r: r.pop('driver_host_inspection'),
                           lambda r: r['driver_host']['libraries'].clear(),
                           lambda r: r['commands'].pop(),
                           lambda r: r['commands'][12]['argv'].remove('--offline'),
                           lambda r: r['commands'][-1].update(stdout_base64='')):
                with self.subTest(lane=lane, mutate=mutate):
                    changed = copy.deepcopy(original)
                    mutate(changed)
                    inputs[2].write_text(json.dumps(changed))
                    self.assertEqual(self.release_receipt(macos, linux).returncode, 1)
            inputs[2].write_text(json.dumps(original))
        legacy = self.release_inputs('linux')
        self.assertEqual(self.release_receipt(macos, legacy).returncode, 1)

    def test_release_receipt_reports_unreadable_archive_by_lane(self):
        macos, linux = self.release_inputs('macos'), self.release_inputs('linux')
        member = tarfile.TarInfo('koven-preview/licenses/large-file')
        member.size = 1 << 20
        long_archive, _ = self.package(extra_members=((member, bytes(member.size)),))
        encoder = zlib.compressobj(wbits=31)
        # Keep a readable tar prefix so the invalid block is reached during traversal.
        prefix = encoder.compress(gzip.decompress(long_archive.read_bytes())[:1 << 19])
        invalid_deflate = prefix + encoder.flush(zlib.Z_FULL_FLUSH) + b'\x07'
        for lane, (archive, checksum, _) in (('macos', macos), ('linux', linux)):
            original = archive.read_bytes()
            original_checksum = checksum.read_bytes()
            for name, data in (('not tar', b'not a tar archive'),
                               ('truncated gzip', original[:64]),
                               ('invalid deflate', invalid_deflate)):
                with self.subTest(lane=lane, archive=name):
                    archive.write_bytes(data)
                    checksum.write_text(f'{hashlib.sha256(data).hexdigest()}  {archive.name}\n')
                    result = self.release_receipt(macos, linux)
                    self.assertEqual((result.returncode, result.stdout), (1, b''))
                    self.assertEqual(result.stderr, f'preview release: {lane}: invalid preview archive\n'.encode())
            archive.write_bytes(original)
            checksum.write_bytes(original_checksum)

    def test_release_receipt_rejects_loader_observations_that_lack_llvm(self):
        macos, linux = self.release_inputs('macos'), self.release_inputs('linux')
        accepted = self.release_receipt(macos, linux)
        self.assertEqual(accepted.returncode, 0, accepted.stderr.decode())
        for lane, path, stream, output, diagnostic in (
            ('linux', linux[2], 'stdout_base64', b'\tlibLLVM => not found\n', b'unresolved ELF dependency'),
            ('macos', macos[2], 'stderr_base64', b'', b'actual dyld loading closure differs'),
        ):
            with self.subTest(lane=lane):
                original = path.read_bytes()
                receipt = json.loads(original)
                probe, = receipt['host_inspection']['commands']
                probe[stream] = base64.b64encode(output).decode()
                path.write_text(json.dumps(receipt), encoding='utf-8')
                try:
                    rejected = self.release_receipt(macos, linux)
                finally:
                    path.write_bytes(original)
                self.assertEqual(rejected.returncode, 1, rejected.stderr.decode())
                self.assertEqual(rejected.stdout, b'')
                self.assertIn(diagnostic, rejected.stderr)

    def test_release_receipt_rejects_linux_loader_path_outside_system_installation(self):
        macos, linux = self.release_inputs('macos'), self.release_inputs('linux')
        accepted = self.release_receipt(macos, linux)
        self.assertEqual(accepted.returncode, 0, accepted.stderr.decode())

        receipt_path = linux[2]
        receipt = json.loads(receipt_path.read_bytes())
        probe, = receipt['host_inspection']['commands']
        stdout = base64.b64decode(probe['stdout_base64'])
        self.assertIn(b'/lib/libLLVM', stdout)
        probe['stdout_base64'] = base64.b64encode(stdout.replace(b'/lib/libLLVM', b'/tmp/libLLVM', 1)).decode()
        receipt_path.write_text(json.dumps(receipt), encoding='utf-8')

        rejected = self.release_receipt(macos, linux)
        self.assertEqual(rejected.returncode, 1, rejected.stderr.decode())
        self.assertEqual(rejected.stdout, b'')
        self.assertIn(b'ELF dependency path is outside the documented installation', rejected.stderr)

    def test_release_receipt_rejects_linux_loader_paths_that_contradict_host_libraries(self):
        macos, linux = self.release_inputs('macos'), self.release_inputs('linux')
        receipt_path = linux[2]
        receipt = json.loads(receipt_path.read_bytes())
        probe, = receipt['host_inspection']['commands']
        original = base64.b64decode(probe['stdout_base64'])
        for replacement in (b'/lib/libffi.so.8', b'/lib/x86_64-linux-gnu/libLLVM'):
            with self.subTest(path=replacement):
                changed = original.replace(b'/lib/libLLVM', replacement, 1)
                probe['stdout_base64'] = base64.b64encode(changed).decode()
                receipt_path.write_text(json.dumps(receipt), encoding='utf-8')

                rejected = self.release_receipt(macos, linux)
                self.assertEqual(rejected.returncode, 1, rejected.stderr.decode())
                self.assertEqual(rejected.stdout, b'')
                self.assertIn(b'ELF dependency path differs from the install receipt: libLLVM', rejected.stderr)

    def test_release_receipt_rejects_conflicting_linux_loader_rows(self):
        macos, linux = self.release_inputs('macos'), self.release_inputs('linux')
        accepted = self.release_receipt(macos, linux)
        self.assertEqual(accepted.returncode, 0, accepted.stderr.decode())

        receipt_path = linux[2]
        receipt = json.loads(receipt_path.read_bytes())
        probe, = receipt['host_inspection']['commands']
        original = base64.b64decode(probe['stdout_base64'])
        contradicted = b'\tlibLLVM => /tmp/unexpected/libLLVM (0x3000)\n' + original
        probe['stdout_base64'] = base64.b64encode(contradicted).decode()
        receipt_path.write_text(json.dumps(receipt), encoding='utf-8')

        rejected = self.release_receipt(macos, linux)
        self.assertEqual(rejected.returncode, 1, rejected.stderr.decode())
        self.assertEqual(rejected.stdout, b'')
        self.assertIn(b'duplicate ELF dependency: libLLVM', rejected.stderr)

    def test_release_receipt_accepts_the_archived_consumer_from_both_packages(self):
        consumer = self.root / 'archived-check-preview-install.py'
        archived = Path(self.consumer.__file__).read_bytes() + b'\n# Archived checker revision\n'
        consumer.write_bytes(archived)
        with mock.patch.object(self.consumer, '__file__', str(consumer)):
            macos, linux = self.release_inputs('macos'), self.release_inputs('linux')

        result = self.release_receipt(macos, linux)
        self.assertEqual(result.returncode, 0, result.stderr.decode())
        receipt = json.loads(result.stdout)
        for candidate in receipt['candidates'].values():
            self.assertEqual(candidate['tools_sha256']['tools/check_preview_install.py'],
                             hashlib.sha256(archived).hexdigest())

        linux_receipt = linux[2]
        recorded = json.loads(linux_receipt.read_bytes())
        local = Path(self.consumer.__file__).read_bytes()
        recorded['manifest']['files']['tools/check_preview_install.py']['sha256'] = hashlib.sha256(local).hexdigest()
        linux_receipt.write_text(json.dumps(recorded))
        result = self.release_receipt(macos, linux)
        self.assertEqual(result.returncode, 1, result.stderr.decode())
        self.assertEqual(result.stdout, b'')
        self.assertIn(b'install receipt is not bound to the supplied archive', result.stderr)

    def test_release_receipt_checks_packaged_dependency_preparation(self):
        macos = self.release_inputs('macos', prepare_dependencies=True)
        linux = self.release_inputs('linux', prepare_dependencies=True)
        required = '--require-dependency-preparation'
        valid = self.release_receipt(macos, linux, required)
        self.assertEqual(valid.returncode, 0, valid.stderr.decode())
        self.assertEqual(self.release_receipt(macos, linux).stdout, valid.stdout)

        receipt = linux[2]
        original = json.loads(receipt.read_bytes())
        for change, message in (
            ({'exit': 1}, b'dependency preparation did not complete successfully'),
            ({'cwd': str(self.root)}, b'dependency preparation argv or cwd differs'),
        ):
            with self.subTest(change=change):
                result = copy.deepcopy(original)
                result['preparation'][0].update(change)
                receipt.write_text(json.dumps(result))
                rejected = self.release_receipt(macos, linux)
                self.assertEqual(rejected.returncode, 1, rejected.stderr.decode())
                self.assertEqual(rejected.stdout, b'')
                self.assertIn(message, rejected.stderr)

        original['preparation'] = []
        receipt.write_text(json.dumps(original))
        optional = self.release_receipt(macos, linux)
        self.assertEqual(optional.returncode, 0, optional.stderr.decode())
        rejected = self.release_receipt(macos, linux, required)
        self.assertEqual(rejected.returncode, 1, rejected.stderr.decode())
        self.assertEqual(rejected.stdout, b'')
        self.assertIn(b'install receipt must contain one dependency preparation command', rejected.stderr)

    def test_release_receipt_requires_an_exact_preparation_timeout_and_expectation(self):
        macos = self.release_inputs('macos', prepare_dependencies=True)
        linux = self.release_inputs('linux', prepare_dependencies=True)
        receipt = linux[2]
        original = json.loads(receipt.read_bytes())
        for field, invalid_values in (
            ('timeout_seconds', (0, '1200', 1200.0)),
            ('expected', ({'exit': 0},)),
        ):
            for invalid in (*invalid_values, 'missing'):
                with self.subTest(field=field, invalid=invalid):
                    result = copy.deepcopy(original)
                    record = result['preparation'][0]
                    if invalid == 'missing':
                        del record[field]
                    else:
                        record[field] = invalid
                    receipt.write_text(json.dumps(result))
                    rejected = self.release_receipt(macos, linux)
                    self.assertEqual(rejected.returncode, 1, rejected.stderr.decode())
                    self.assertEqual(rejected.stdout, b'')
                    self.assertIn(b'dependency preparation timeout or expected result', rejected.stderr)

    def test_release_receipt_rejects_cross_commit_and_same_target(self):
        macos, other_source = self.release_inputs('macos'), self.release_inputs('linux', 'b' * 40)
        for linux, message in [(other_source, b'source commit'), (macos, b'target')]:
            with self.subTest(message=message):
                result = self.release_receipt(macos, linux)
                self.assertEqual(result.returncode, 1, result.stderr.decode())
                self.assertEqual(result.stdout, b'')
                self.assertIn(message, result.stderr)

    def test_release_receipt_rejects_inconsistent_inputs_under_the_same_commit(self):
        macos = self.release_inputs('macos')
        for changes, sample, message in [
            ({'source_tree': 'd' * 40}, False, b'source_tree'),
            ({'lock_sha256': 'e' * 64}, False, b'lock_sha256'),
            (None, True, b'different parameter-report inputs'),
        ]:
            with self.subTest(message=message):
                linux = self.release_inputs('linux', manifest_changes=changes, edit_example=sample)
                result = self.release_receipt(macos, linux)
                self.assertEqual(result.returncode, 1, result.stderr.decode())
                self.assertEqual(result.stdout, b'')
                self.assertIn(message, result.stderr)

    def test_release_receipt_rejects_incomplete_or_changed_receipts(self):
        macos, linux = self.release_inputs('macos'), self.release_inputs('linux')
        receipt_file = linux[2]
        original = json.loads(receipt_file.read_bytes())
        for mutation, message in [
            (lambda record: record.update(archive_sha256='0' * 64), b'archive'),
            (lambda record: record['commands'].pop(), b'twelve'),
            (lambda record: record['commands'][1].update(stdout_base64='Zm9yZ2Vk'), b'stdout'),
            (lambda record: record['commands'][1]['argv'].append('wrong'), b'argv'),
            (lambda record: record['commands'][1].update(failure='contradiction'), b'command 2'),
            (lambda record: record['cleanup'].update(removed=False), b'cleanup'),
            (lambda record: record['cleanup'].update(retained_for_failure='contradiction'), b'cleanup'),
            (lambda record: record['sentinel'].update(verification_error='contradiction'), b'sentinel'),
            (lambda record: record['sentinel'].pop('path'), b'sentinel'),
            (lambda record: record['sentinel'].update(path='/elsewhere/sentinel'), b'sentinel'),
            (lambda record: record['host'].update(arch='arm64'), b'host'),
        ]:
            with self.subTest(message=message):
                altered = copy.deepcopy(original)
                mutation(altered)
                receipt_file.write_text(json.dumps(altered))
                result = self.release_receipt(macos, linux)
                self.assertEqual(result.returncode, 1, result.stderr.decode())
                self.assertEqual(result.stdout, b'')
                self.assertIn(message, result.stderr)

    def test_release_receipt_checks_every_command_environment(self):
        macos, linux = self.release_inputs('macos'), self.release_inputs('linux')
        for inputs, override in ((macos, 'DYLD_LIBRARY_PATH'), (linux, 'LD_LIBRARY_PATH')):
            receipt = inputs[2]
            original = receipt.read_bytes()
            for changed, message in (
                (None, b'command 2 has no valid recorded environment'),
                ({'PATH': 1}, b'command 2 has no valid recorded environment'),
                ({override: '/tmp/unexpected-library-path'}, b'loader overrides are not supported'),
            ):
                with self.subTest(override=override, environment=changed):
                    data = json.loads(original)
                    command = data['commands'][1]
                    if changed is None:
                        del command['env']
                    else:
                        command['env'] = changed
                    receipt.write_text(json.dumps(data))
                    result = self.release_receipt(macos, linux)
                    self.assertEqual(result.returncode, 1, result.stderr.decode())
                    self.assertEqual(result.stdout, b'')
                    self.assertIn(message, result.stderr)
            receipt.write_bytes(original)

    def test_release_receipt_rejects_nul_in_the_cleanup_sentinel_path(self):
        inputs = {lane: self.release_inputs(lane) for lane in ('macos', 'linux')}
        for lane, (archive, checksum, receipt) in inputs.items():
            with self.subTest(lane=lane):
                result = json.loads(receipt.read_bytes())
                result['sentinel']['path'] += '\0'
                malformed = self.root / f'malformed-sentinel-{lane}.json'
                malformed.write_text(json.dumps(result))
                candidates = {**inputs, lane: (archive, checksum, malformed)}

                rejected = self.release_receipt(candidates['macos'], candidates['linux'])
                self.assertEqual(rejected.returncode, 1, rejected.stderr.decode())
                self.assertEqual(rejected.stdout, b'')
                self.assertIn(f'preview release: {lane}:'.encode(), rejected.stderr)
                self.assertIn(b'install receipt path must be canonical and absolute', rejected.stderr)

    def test_release_receipt_rejects_different_packaged_tools(self):
        macos = self.release_inputs('macos')
        linux = self.release_inputs('linux', edit_tool=True)
        result = self.release_receipt(macos, linux)
        self.assertEqual(result.returncode, 1, result.stderr.decode())
        self.assertEqual(result.stdout, b'')
        self.assertIn(b'candidates differ in packaged tool tools/preview_manager.py', result.stderr)

    def test_release_receipt_requires_chinese_characters_and_spaces_in_directories(self):
        macos, linux = self.release_inputs('macos'), self.release_inputs('linux')
        receipt_file = linux[2]
        original = json.loads(receipt_file.read_bytes())
        for directory, changed_name in (
            (Path(original['project_paths'][2]), 'plain project 3'),
            (Path(original['install_path']).parent, '安装中文空格'),
        ):
            with self.subTest(changed_name=changed_name):
                old, new = str(directory), str(directory.with_name(changed_name))

                def relocate(value):
                    if value == old or value.startswith(old + '/'):
                        return new + value[len(old):]
                    return value

                receipt = copy.deepcopy(original)
                receipt['install_path'] = relocate(receipt['install_path'])
                receipt['project_paths'] = [relocate(path) for path in receipt['project_paths']]
                for command in receipt['commands']:
                    command['cwd'] = relocate(command['cwd'])
                    command['argv'] = [relocate(argument) for argument in command['argv']]
                receipt_file.write_text(json.dumps(receipt, ensure_ascii=False))
                result = self.release_receipt(macos, linux)
                self.assertEqual(result.returncode, 1, result.stderr.decode())
                self.assertEqual(result.stdout, b'')
                self.assertIn(b'Chinese characters and a space', result.stderr)

    def test_four_independent_cases_execute_twelve_commands_and_clean_only_owned_paths(self):
        archive, checksum = self.package()
        with mock.patch.object(self.consumer.subprocess, 'run', side_effect=self.mock_execute):
            self.assertEqual(self.install(archive, checksum), 0)
        results = self.results()
        self.assertTrue(results['success'])
        self.assertEqual(len(results['commands']), 12)
        self.assertEqual(len({row['cwd'] for row in results['commands']}), 4)
        self.assertIn('中文 空格', results['install_path'])
        self.assertEqual(results['commands'][-1]['argv'][-1], '')
        self.assertTrue(results['sentinel']['unchanged'])
        self.assertTrue(results['cleanup']['removed'])
        self.assertFalse(Path(results['owned_root']).exists())
        self.assertEqual(self.sibling.read_bytes(), b'user data untouched')
        self.assertEqual(list(self.work.iterdir()), [self.sibling])

    def test_dual_tool_candidate_runs_both_binaries_after_offline_validation(self):
        archive, checksum = self.dual_tool_package()
        with mock.patch.object(self.consumer, 'extract_verified') as extract, \
                mock.patch.object(self.consumer.subprocess, 'run') as execute:
            manifest = self.consumer.verify_dual_tool_candidate(archive, checksum)
            self.assertEqual(set(manifest['binaries']), {'bin/koven', 'bin/kovenc'})
            extract.assert_not_called()
            execute.assert_not_called()
        with mock.patch.object(self.consumer.subprocess, 'run', side_effect=self.mock_execute):
            self.assertEqual(self.install(archive, checksum, prepare_dependencies=True), 0)
        result = self.results()
        self.assertEqual(result['schema'], 'koven.preview.install.v2')
        self.assertTrue(result['cleanup']['removed'])
        self.assertEqual(len(result['commands']), 15)
        driver = str(Path(result['install_path']) / 'bin/koven')
        build, artifact, run = result['commands'][-3:]
        self.assertEqual(build['argv'][:3], [driver, 'build', '--offline'])
        self.assertEqual(build['argv'][-1], 'driver-program')
        self.assertEqual(artifact['argv'][0], str(Path(build['cwd']) / 'driver-program'))
        self.assertEqual(run['argv'][:2], [driver, 'run'])
        self.assertEqual(run['argv'][-3:], ['alpha', '你好', 'tail'])

    def test_dual_tool_driver_must_succeed_even_after_compiler_passes(self):
        def broken_driver(command, **kwargs):
            if Path(command[0]).name == 'koven':
                return subprocess.CompletedProcess(command, 2, b'', b'failed')
            return self.mock_execute(command, **kwargs)

        with mock.patch.object(self.consumer.subprocess, 'run', side_effect=broken_driver):
            self.assertEqual(self.install(*self.dual_tool_package()), 1)
        self.assertEqual(len(self.results()['commands']), 13)
        self.assertFalse(self.results()['commands'][-1]['success'])

    def test_dual_tool_corruption_and_foreign_bootstrap_fail_before_extraction(self):
        def mismatch(files, manifest):
            path, data = 'tools/check_preview_install.py', b'# mismatched bootstrap'
            files[path] = data, 0o644
            manifest['files'][path].update(sha256=hashlib.sha256(data).hexdigest(), size=len(data))

        for mutate in (mismatch, lambda f, m: m.pop('driver_host'),
                       lambda f, m: f.update({'bin/koven': (b'corrupt', 0o755)})):
            with self.subTest(mutate=mutate), mock.patch.object(self.consumer, 'extract_verified') as extract:
                self.assertEqual(self.install(*self.dual_tool_package(mutate)), 1)
                extract.assert_not_called()

    def test_legacy_preview_remains_readable_but_cannot_claim_two_tools(self):
        def old_consumer(files, manifest):
            path, data = 'tools/check_preview_install.py', b'# older v1 bootstrap\n'
            files[path] = data, 0o644
            manifest['files'][path].update(sha256=hashlib.sha256(data).hexdigest(), size=len(data))

        legacy = self.package(old_consumer)
        manifest, _ = self.consumer.verify_archive(*legacy, bind_local_consumer=False)
        self.assertNotIn('bin/koven', manifest['files'])
        with self.assertRaisesRegex(ValueError, 'bootstrap differs'):
            self.consumer.verify_archive(*legacy)
        with self.assertRaisesRegex(ValueError, 'manifest identity'):
            self.consumer.verify_dual_tool_candidate(*legacy)
        known = manifest['files']['tools/check_preview_install.py']['sha256']
        with mock.patch.object(self.consumer, 'LEGACY_BOOTSTRAP', known):
            self.consumer.verify_archive(*legacy)
            with self.assertRaisesRegex(ValueError, 'bootstrap differs'):
                self.consumer.verify_archive(*self.dual_tool_package(old_consumer))
        forged = self.package(lambda files, manifest: manifest.update(binaries={'bin/koven': {}}))
        with self.assertRaisesRegex(ValueError, 'binary identity'):
            self.consumer.verify_archive(*forged)

    def test_dual_tool_candidate_rejects_duplicate_binary_even_with_matching_provenance(self):
        # Both digests and build.json match, but a driver installed twice would invoke itself.
        archive = self.dual_tool_package(driver=b'mock binary')
        with self.assertRaisesRegex(ValueError, 'distinct'):
            self.consumer.verify_dual_tool_candidate(*archive)

    def test_dual_tool_candidate_binds_each_executable_to_build_and_file(self):
        for path in ('bin/koven', 'bin/kovenc'):
            def lose_permission(files, manifest):
                files[path] = files[path][0], 0o644
                manifest['files'][path]['mode'] = 0o644

            def corrupt_bytes(files, manifest):
                data, mode = files[path]
                files[path] = b'!' + data[1:], mode

            for diagnostic, mutate in (
                    ('file list', lambda files, m: files.pop(path)),
                    ('missing required', lambda files, m: m['files'].pop(path)),
                    ('not executable', lose_permission),
                    ('checksum, size or mode', corrupt_bytes),
                    ('binary identity', lambda files, m: m['binaries'].pop(path)),
                    ('binary identity', lambda files, m: m['binaries'][path].update(source_commit='d' * 40)),
                    ('binary identity', lambda files, m: m['binaries'][path].update(target='x86_64-unknown-linux-gnu')),
                    ('binary identity', lambda files, m: m['binaries'][path].update(sha256='e' * 64))):
                with self.subTest(path=path, mutation=mutate):
                    with self.assertRaisesRegex(ValueError, diagnostic):
                        self.consumer.verify_dual_tool_candidate(*self.dual_tool_package(mutate))

    def test_dual_tool_candidate_requires_matching_provenance_and_build_command(self):
        def stale_provenance(files, manifest):
            path = 'provenance/build.json'
            build = json.loads(files[path][0])
            build['binaries']['bin/koven']['sha256'] = 'f' * 64
            data = json.dumps(build).encode()
            files[path] = data, 0o644
            manifest['files'][path].update(sha256=hashlib.sha256(data).hexdigest(), size=len(data))

        for diagnostic, mutate in (
                ('missing required', lambda files, m: m['files'].pop('provenance/build.json')),
                ('build provenance binaries', stale_provenance),
                ('build provenance', lambda files, m: m.update(source_tree='e' * 40)),
                ('build command', lambda files, m: m['build_argv'].remove('koven')),
                ('binary identity', lambda files, m: m.update(binary_sha256='e' * 64))):
            with self.subTest(mutation=mutate):
                with self.assertRaisesRegex(ValueError, diagnostic):
                    self.consumer.verify_dual_tool_candidate(*self.dual_tool_package(mutate))
        archive, checksum = self.dual_tool_package()
        checksum.write_text('0' * 64 + '  ' + archive.name + '\n')
        with self.assertRaisesRegex(ValueError, 'archive SHA256'):
            self.consumer.verify_dual_tool_candidate(archive, checksum)

    def test_corrupt_checksum_fails_without_running_package_tools(self):
        archive, checksum = self.package()
        checksum.write_text('0' * 64 + '  ' + archive.name + '\n')
        with mock.patch.object(self.consumer.subprocess, 'run') as execute:
            self.assertEqual(self.install(archive, checksum), 1)
            self.assertEqual(execute.call_count, 0)
        self.assertFalse(self.results()['success'])
        self.assertEqual(self.results()['commands'], [])

    def test_missing_extra_tampered_and_bootstrap_mismatch_files_fail_before_execution(self):
        mutations = [
            lambda files, manifest: files.pop('README.md'),
            lambda files, manifest: files.update({'undeclared.txt': (b'extra', 0o644)}),
            lambda files, manifest: files.update({'bin/kovenc': (b'changed', 0o755)}),
            lambda files, manifest: manifest['files'].pop('README.md'),
            lambda files, manifest: files.update({'tools/check_preview_install.py': (b'pass\n', 0o644)}),
            lambda files, manifest: manifest['files']['bin/kovenc'].update(mode=0o644),
        ]
        for mutate in mutations:
            with self.subTest(mutate=mutate):
                archive, checksum = self.package(mutate)
                with mock.patch.object(self.consumer.subprocess, 'run') as execute:
                    self.assertEqual(self.install(archive, checksum), 1)
                    self.assertEqual(execute.call_count, 0)
                self.assertFalse(self.results()['success'])

    def test_valid_manifest_hash_cannot_substitute_another_bootstrap(self):
        def mutate(files, manifest):
            path, data = 'tools/check_preview_install.py', b'pass\n'
            files[path] = (data, 0o644)
            manifest['files'][path].update(sha256=hashlib.sha256(data).hexdigest(), size=len(data))
        archive, checksum = self.package(mutate)
        with mock.patch.object(self.consumer.subprocess, 'run') as execute:
            self.assertEqual(self.install(archive, checksum), 1)
            self.assertEqual(execute.call_count, 0)
        self.assertIn('consumer bootstrap differs', self.results()['failure'])

    def test_nonexecutable_cli_is_rejected_even_if_manifest_and_archive_agree(self):
        def mutate(files, manifest):
            data, _ = files['bin/kovenc']
            files['bin/kovenc'] = (data, 0o644)
            manifest['files']['bin/kovenc']['mode'] = 0o644
        archive, checksum = self.package(mutate)
        with mock.patch.object(self.consumer.subprocess, 'run') as execute:
            self.assertEqual(self.install(archive, checksum), 1)
            self.assertEqual(execute.call_count, 0)
        self.assertIn('CLI is not executable', self.results()['failure'])

    def test_file_cannot_also_be_an_archive_parent_directory(self):
        def add_conflicting_files(files, manifest):
            for path in ('licenses/notes', 'licenses/notes/README'):
                data = b'license text'
                files[path] = (data, 0o644)
                manifest['files'][path] = {'sha256': hashlib.sha256(data).hexdigest(),
                                           'size': len(data), 'mode': 0o644}

        archive, checksum = self.package(add_conflicting_files)
        with self.assertRaisesRegex(ValueError, 'archive file is also a directory: koven-preview/licenses/notes'):
            self.consumer.verify_archive(archive, checksum)
        with mock.patch.object(self.consumer, 'extract_verified') as extract:
            self.assertEqual(self.install(archive, checksum), 1)
        extract.assert_not_called()
        self.assertIn('archive file is also a directory', self.results()['failure'])

    def test_links_traversal_duplicate_and_extra_directories_are_rejected(self):
        for name, kind in [('koven-preview/../escape', tarfile.REGTYPE),
                           ('/absolute', tarfile.REGTYPE),
                           ('koven-preview/bin/link', tarfile.SYMTYPE),
                           ('koven-preview/bin/hard', tarfile.LNKTYPE),
                           ('koven-preview/bin/kovenc', tarfile.REGTYPE),
                           ('koven-preview/extra', tarfile.DIRTYPE)]:
            with self.subTest(name=name):
                info = tarfile.TarInfo(name)
                info.type = kind
                info.linkname = 'kovenc' if kind in (tarfile.SYMTYPE, tarfile.LNKTYPE) else ''
                archive, checksum = self.package(extra_members=[(info, b'' if kind == tarfile.REGTYPE else None)])
                with mock.patch.object(self.consumer.subprocess, 'run') as execute:
                    self.assertEqual(self.install(archive, checksum), 1)
                    self.assertEqual(execute.call_count, 0)

    def test_missing_cases_or_oracles_cannot_be_zero_command_success(self):
        for mutation in (lambda row: row.update(cases=[]),
                         lambda row: row.update(cases=row['cases'][:3]),
                         lambda row: row['cases'][0].pop('artifact'),
                         lambda row: row['cases'][0]['artifact'].pop('stderr')):
            with self.subTest(mutation=mutation):
                def mutate(files, manifest):
                    row = json.loads(json.dumps(self.row))
                    mutation(row)
                    path = 'examples/parameter-report/contract.json'
                    data = json.dumps(row).encode()
                    files[path] = (data, 0o644)
                    manifest['files'][path].update(sha256=hashlib.sha256(data).hexdigest(), size=len(data))
                archive, checksum = self.package(mutate)
                with mock.patch.object(self.consumer.subprocess, 'run') as execute:
                    self.assertEqual(self.install(archive, checksum), 1)
                    self.assertEqual(execute.call_count, 0)
                self.assertEqual(self.results()['commands'], [])

    def test_timeout_retains_original_bytes_command_and_owned_directory(self):
        archive, checksum = self.package()
        with mock.patch.object(self.consumer.subprocess, 'run',
                               side_effect=subprocess.TimeoutExpired(['kovenc'], 120,
                                                                     output=b'\xffpartial\r\n', stderr=b'\x80err')):
            self.assertEqual(self.install(archive, checksum), 1)
        results = self.results()
        command = results['commands'][0]
        self.assertTrue(command['timed_out'])
        self.assertIsNone(command['exit'])
        self.assertEqual(base64.b64decode(command['stdout_base64']), b'\xffpartial\r\n')
        self.assertEqual(base64.b64decode(command['stderr_base64']), b'\x80err')
        self.assertIn('env', command)
        self.assertGreaterEqual(command['elapsed_seconds'], 0)
        self.assertTrue(Path(results['owned_root']).exists())
        self.assertTrue(results['sentinel']['unchanged'])

    def test_unavailable_command_is_a_recorded_failure(self):
        archive, checksum = self.package()
        with mock.patch.object(self.consumer.subprocess, 'run', side_effect=FileNotFoundError('missing executable')):
            self.assertEqual(self.install(archive, checksum), 1)
        command = self.results()['commands'][0]
        self.assertIsNone(command['exit'])
        self.assertFalse(command['success'])
        self.assertIn('could not start', command['failure'])

    def test_newline_normalization_and_nonzero_exit_are_not_accepted(self):
        archive, checksum = self.package()
        for output in (subprocess.CompletedProcess([], 0, b'\r\n', b''),
                       subprocess.CompletedProcess([], 1, b'', b''),
                       subprocess.CompletedProcess([], 0, b'', b'warning')):
            with self.subTest(output=output):
                with mock.patch.object(self.consumer.subprocess, 'run', return_value=output):
                    self.assertEqual(self.install(archive, checksum), 1)
                self.assertFalse(self.results()['success'])

    def test_host_mismatch_prevents_smoke_and_records_host(self):
        def mutate(files, manifest):
            path = 'tools/preview_host.py'
            data = (b'def inspect_host(binary, evidence=None):\n return {"mock": True}\n'
                    b'def compare_hosts(producer, consumer):\n return ["LLVM mismatch"]\n')
            files[path] = (data, 0o644)
            manifest['files'][path].update(sha256=hashlib.sha256(data).hexdigest(), size=len(data))
        archive, checksum = self.package(mutate)
        with mock.patch.object(self.consumer.subprocess, 'run') as execute:
            self.assertEqual(self.install(archive, checksum), 1)
            self.assertEqual(execute.call_count, 0)
        self.assertEqual(self.results()['host'], {'mock': True})
        self.assertIn('LLVM mismatch', self.results()['failure'])

    def test_target_and_declared_host_must_agree_before_package_execution(self):
        for target in ('mock-target', 'x86_64-unknown-linux-gnu'):
            archive, checksum = self.package(lambda files, manifest: manifest.update(target=target))
            with mock.patch.object(self.consumer.subprocess, 'run') as execute:
                self.assertEqual(self.install(archive, checksum), 1)
                self.assertEqual(execute.call_count, 0)
            self.assertIn('target', self.results()['failure'])

    def test_missing_source_or_toolchain_identity_is_not_an_acceptable_candidate(self):
        for field in ('source_tree', 'lock_sha256', 'rustc', 'cargo', 'build_argv', 'binary_sha256'):
            with self.subTest(field=field):
                archive, checksum = self.package(lambda files, manifest: manifest.pop(field))
                with mock.patch.object(self.consumer.subprocess, 'run') as execute:
                    self.assertEqual(self.install(archive, checksum), 1)
                    self.assertEqual(execute.call_count, 0)

    def test_packaged_build_provenance_must_match_manifest_before_execution(self):
        fields = ('source_commit', 'source_tree', 'lock_sha256', 'target', 'profile',
                  'rustc', 'cargo', 'build_argv', 'binary_sha256')
        for field, value in ((None, None), ('source_commit', 'd' * 40),
                             ('build_argv', ['cargo', 'check', '--locked', '--release'])):
            with self.subTest(field=field):
                def add_provenance(files, manifest):
                    build = {key: manifest[key] for key in fields}
                    if field is not None:
                        build[field] = value
                    data = json.dumps(build).encode()
                    path = 'provenance/build.json'
                    files[path] = (data, 0o644)
                    manifest['files'][path] = {'sha256': hashlib.sha256(data).hexdigest(),
                                               'size': len(data), 'mode': 0o644}

                archive, checksum = self.package(add_provenance)
                if field is None:
                    self.consumer.verify_archive(archive, checksum)
                    continue
                with mock.patch.object(self.consumer.subprocess, 'run',
                                       side_effect=AssertionError('unexpected package command')) as execute:
                    self.assertEqual(self.install(archive, checksum, prepare_dependencies=True), 1)
                    execute.assert_not_called()
                self.assertIn(f'preview build provenance {field} differs from manifest', self.results()['failure'])

    def test_host_inspection_failure_preserves_partial_raw_command_evidence(self):
        host = mock.Mock()
        error = ValueError('loaded library differs')
        error.evidence = {'commands': [{'exit': 5, 'stdout_base64': 'b3V0', 'stderr_base64': 'ZXJy'}],
                          'partial': {'llvm_version': '21.1.8'}}
        host.inspect_host.side_effect = error
        archive, checksum = self.package()
        with mock.patch.object(self.consumer, 'import_tool', return_value=host):
            self.assertEqual(self.install(archive, checksum), 1)
        self.assertEqual(self.results()['host_failure'], error.evidence)
        self.assertEqual(self.results()['commands'], [])

    def test_special_files_are_not_regular_package_files(self):
        for kind in (tarfile.FIFOTYPE, tarfile.CHRTYPE, tarfile.BLKTYPE, tarfile.CONTTYPE):
            with self.subTest(kind=kind):
                info = tarfile.TarInfo('koven-preview/licenses/special')
                info.type = kind
                archive, checksum = self.package(extra_members=[(info, b'' if kind == tarfile.CONTTYPE else None)])
                with mock.patch.object(self.consumer.subprocess, 'run') as execute:
                    self.assertEqual(self.install(archive, checksum), 1)
                    self.assertEqual(execute.call_count, 0)
                self.assertIn('unsupported archive member', self.results()['failure'])

    def test_successful_host_preflight_does_not_hide_any_native_command_failure(self):
        # The package's synthetic host preflight returns []; native execution still
        # owns success. These are protocol injections, never real native evidence.
        for fail_at in range(1, 13):
            with self.subTest(fail_at=fail_at):
                archive, checksum = self.package()
                calls = []
                def execute(command, **kwargs):
                    calls.append(command)
                    result = self.mock_execute(command, **kwargs)
                    if len(calls) == fail_at:
                        return subprocess.CompletedProcess(command, 99, result.stdout, b'injected failure')
                    return result
                with mock.patch.object(self.consumer.subprocess, 'run', side_effect=execute):
                    self.assertEqual(self.install(archive, checksum), 1)
                results = self.results()
                self.assertFalse(results['success'])
                self.assertEqual(len(results['commands']), fail_at)
                self.assertFalse(results['cleanup']['removed'])
                self.assertTrue(results['sentinel']['unchanged'])

    def test_successful_twelve_commands_do_not_hide_cleanup_failure(self):
        archive, checksum = self.package()
        with mock.patch.object(self.consumer.subprocess, 'run', side_effect=self.mock_execute), \
                mock.patch.object(self.consumer.shutil, 'rmtree', side_effect=OSError('injected cleanup failure')):
            self.assertEqual(self.install(archive, checksum), 1)
        results = self.results()
        self.assertEqual(len(results['commands']), 12)
        self.assertFalse(results['success'])
        self.assertFalse(results['cleanup']['removed'])
        self.assertTrue(results['sentinel']['unchanged'])

    def test_cleanup_cannot_succeed_if_sibling_sentinel_was_changed(self):
        archive, checksum = self.package()
        def execute(command, **kwargs):
            result = self.mock_execute(command, **kwargs)
            if '--' in command and command[-1] == '':
                (kwargs['cwd'].parent / '同级 哨兵.txt').write_bytes(b'changed')
            return result
        with mock.patch.object(self.consumer.subprocess, 'run', side_effect=execute):
            self.assertEqual(self.install(archive, checksum), 1)
        self.assertEqual(len(self.results()['commands']), 12)
        self.assertFalse(self.results()['sentinel']['unchanged'])
        self.assertFalse(self.results()['success'])
        self.assertEqual(self.sibling.read_bytes(), b'user data untouched')

    def test_sentinel_directory_error_does_not_prevent_failure_evidence(self):
        archive, checksum = self.package()
        def execute(command, **kwargs):
            result = self.mock_execute(command, **kwargs)
            if '--' in command and command[-1] == '':
                sentinel = kwargs['cwd'].parent / '同级 哨兵.txt'
                sentinel.unlink()
                sentinel.mkdir()
            return result
        with mock.patch.object(self.consumer.subprocess, 'run', side_effect=execute):
            self.assertEqual(self.install(archive, checksum), 1)
        self.assertFalse(self.results()['success'])
        self.assertEqual(len(self.results()['commands']), 12)
        self.assertIn('sentinel', self.results()['failure'])

    def test_dependency_preparation_is_recorded_and_failure_prevents_smoke(self):
        archive, checksum = self.package()
        with mock.patch.object(self.consumer.subprocess, 'run', side_effect=self.mock_execute):
            self.assertEqual(self.install(archive, checksum, prepare_dependencies=True), 0)
        self.assertEqual(len(self.results()['commands']), 12)
        self.assertEqual(len(self.results()['preparation']), 1)
        with mock.patch.object(self.consumer.subprocess, 'run',
                               return_value=subprocess.CompletedProcess([], 1, b'', b'failed')):
            self.assertEqual(self.install(archive, checksum, prepare_dependencies=True), 1)
        self.assertEqual(self.results()['commands'], [])


if __name__ == '__main__':
    unittest.main()
