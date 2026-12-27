"""Version-manager protocol tests; fixture binaries do not prove native execution."""
from contextlib import redirect_stderr, redirect_stdout
import io
import json
from pathlib import Path
import subprocess
import sys
import tarfile
import unittest
from unittest import mock
import zlib

from scripts.tests import test_preview_install as fixture_module

module, ROOT = fixture_module.module, fixture_module.ROOT


class PreviewManagerTests(unittest.TestCase):
    def setUp(self):
        self.fixture = fixture_module.PreviewInstallProtocol()
        self.fixture.setUp()
        self.addCleanup(self.fixture.doCleanups)
        self.root = self.fixture.root / '版本 管理'
        self.manager = module('preview_manager_test', ROOT / 'scripts/preview_manager.py')
        self.archive, self.checksum = self.fixture.package()
        self.validation = mock.patch.object(self.manager.CONSUMER, 'check', return_value=0)
        self.validation.start()
        self.addCleanup(self.validation.stop)
        self.host = mock.patch.object(self.manager, 'check_host')
        self.host.start()
        self.addCleanup(self.host.stop)

    def run_manager(self, command, **kwargs):
        return self.manager.manage(self.root, command, **kwargs)

    def install(self):
        return self.run_manager('install', archive=self.archive, checksum=self.checksum)

    def test_cli_initializes_new_root_once_and_reuses_its_layout(self):
        command = [sys.executable, '-B', str(ROOT / 'scripts/preview_manager.py'),
                   '--root', str(self.root), 'list']
        expected = {'current': None, 'versions': []}

        def list_versions():
            result = subprocess.run(command, capture_output=True, check=True)
            self.assertEqual(result.stderr, b'')
            self.assertEqual(json.loads(result.stdout), expected)

        self.assertFalse(self.root.exists())
        list_versions()
        self.assertEqual((self.root / '.koven-manager').read_text(), self.manager.MARKER)
        members = {path.name: path.stat().st_ino for path in self.root.iterdir()}
        self.assertEqual(members.keys(), {'.koven-manager', '.lock', 'versions'})
        self.assertTrue((self.root / '.lock').is_file())
        self.assertTrue((self.root / 'versions').is_dir())

        list_versions()
        self.assertEqual({path.name: path.stat().st_ino for path in self.root.iterdir()}, members)

    def test_install_query_activate_deactivate_uninstall_preserves_sibling(self):
        version = self.install()['id']
        self.assertEqual(self.run_manager('list')['current'], None)
        self.assertEqual(self.run_manager('list')['versions'][0]['source_commit'], 'a' * 40)
        self.run_manager('use', version=version)
        self.assertEqual((self.root / 'current/bin/kovenc').read_bytes(), b'mock binary')
        with self.assertRaises(ValueError):
            self.run_manager('uninstall', version=version)
        self.run_manager('deactivate')
        self.run_manager('uninstall', version=version)
        self.assertEqual(self.run_manager('list')['versions'], [])
        self.assertEqual(self.fixture.sibling.read_bytes(), b'user data untouched')

    def test_dual_switch_rollback_and_uninstall_keep_legacy_compiler_usable(self):
        legacy = self.install()['id']
        self.run_manager('use', version=legacy)
        self.archive, self.checksum = self.fixture.dual_tool_package(
            prepare=lambda f, m: m.update(source_commit='b' * 40))
        dual = self.install()['id']
        self.run_manager('use', version=dual)
        current = self.root / 'current/bin'
        self.assertEqual((current / 'koven').read_bytes(), b'mock project driver')
        self.assertEqual((current / 'kovenc').read_bytes(), b'mock binary')
        self.run_manager('use', version=legacy)
        self.assertFalse((current / 'koven').exists())
        package = self.root / 'versions' / dual
        path = package / 'manifest.json'
        original = path.read_bytes()
        for mutate in (lambda m: m['files'].pop('bin/koven'),
                       lambda m: m.update(source_tree='c' * 40),
                       lambda m: m['binaries']['bin/koven'].update(target='wrong'),
                       lambda m: m.update(schema='koven.preview.v1')):
            manifest = json.loads(original)
            mutate(manifest)
            path.write_text(json.dumps(manifest))
            with self.assertRaises(ValueError):
                self.run_manager('use', version=dual)
            self.assertEqual(self.run_manager('list')['current'], legacy)
        path.write_bytes(original)
        (package / 'bin/koven').unlink()
        with self.assertRaises(ValueError):
            self.run_manager('use', version=dual)
        self.run_manager('uninstall', version=dual)
        self.assertEqual(self.run_manager('list')['current'], legacy)
        self.assertEqual((current / 'kovenc').read_bytes(), b'mock binary')

    def test_unlisted_driver_in_legacy_bin_is_never_activated(self):
        legacy = self.install()['id']
        (self.root / 'versions' / legacy / 'bin/koven').write_bytes(b'unverified')
        with self.assertRaises(ValueError):
            self.run_manager('use', version=legacy)

    def test_archive_name_does_not_collide_with_private_install_paths(self):
        for name in ('input.sha256', 'extracted'):
            with self.subTest(name=name):
                self.archive, self.checksum = self.fixture.package(name=name)
                original = self.archive.read_bytes()
                checksum = self.checksum.read_bytes()
                result = self.install()
                self.assertEqual(self.run_manager('list')['versions'][0]['id'], result['id'])
                self.run_manager('use', version=result['id'])
                self.assertEqual(self.run_manager('list')['current'], result['id'])
                self.assertEqual(self.archive.read_bytes(), original)
                self.assertEqual(self.checksum.read_bytes(), checksum)
                self.run_manager('deactivate')
                self.run_manager('uninstall', version=result['id'])

    def test_failed_install_keeps_active_version(self):
        version = self.install()['id']
        self.run_manager('use', version=version)
        self.checksum.write_text('corrupt')
        with self.assertRaises(ValueError):
            self.install()
        self.assertEqual(self.run_manager('list')['current'], version)
        self.assertEqual((self.root / 'current/bin/kovenc').read_bytes(), b'mock binary')

    def assert_cli_rejects(self, reason, *args):
        stdout, stderr = io.StringIO(), io.StringIO()
        argv = ['preview_manager', '--root', str(self.root), *map(str, args)]
        with (mock.patch.object(sys, 'argv', argv), redirect_stdout(stdout), redirect_stderr(stderr)):
            self.assertEqual(self.manager.main(), 1)
        self.assertEqual(stdout.getvalue(), '')
        self.assertEqual(stderr.getvalue(), f'preview manager: {reason}\n')

    def test_malformed_archives_report_intended_cli_failure(self):
        first = self.install()['id']
        self.run_manager('use', version=first)

        not_tar = self.fixture.root / 'not-tar.tar.gz'
        not_tar.write_bytes(b'not a tar archive')
        truncated = self.fixture.root / 'truncated.tar.gz'
        truncated.write_bytes(self.archive.read_bytes()[:64])
        corrupted = self.fixture.root / 'corrupted.tar.gz'
        buffer = io.BytesIO()
        with tarfile.open(fileobj=buffer, mode='w') as archive:
            for name, data in (
                ('manifest.json', b'{}'),
                ('bin/kovenc', bytes(1 << 20)),
            ):
                member = tarfile.TarInfo('koven-preview/' + name)
                member.size = len(data)
                archive.addfile(member, io.BytesIO(data))
        raw = buffer.getvalue()
        half = 1 << 19
        compressor = zlib.compressobj(wbits=31)
        first_block = compressor.compress(raw[:half]) + compressor.flush(zlib.Z_FULL_FLUSH)
        last_block = bytearray(compressor.compress(raw[half:]) + compressor.flush(zlib.Z_FINISH))
        # Use an invalid DEFLATE block type after a readable gzip and tar prefix.
        last_block[0] = (last_block[0] & 0xf8) | 0x07
        corrupted.write_bytes(first_block + last_block)
        for archive in (not_tar, truncated, corrupted):
            with self.subTest(archive=archive.name):
                checksum = archive.with_name(archive.name + '.sha256')
                checksum.write_text(f"{self.manager.CONSUMER.sha256(archive)}  {archive.name}\n")
                self.assert_cli_rejects('invalid preview archive', 'install',
                                        '--archive', archive, '--sha256', checksum)
                self.assertEqual(self.run_manager('list')['current'], first)
                self.assertEqual(len(self.run_manager('list')['versions']), 1)

    def test_non_object_installed_manifest_does_not_change_active_version(self):
        first = self.install()['id']
        self.run_manager('use', version=first)
        self.archive, self.checksum = self.fixture.package(
            mutate=lambda _, manifest: manifest.update(source_commit='b' * 40),
        )
        second = self.install()['id']
        (self.root / 'versions' / second / 'manifest.json').write_text('[]')
        for command in (('list',), ('use', second)):
            with self.subTest(command=command[0]):
                self.assert_cli_rejects('installed manifest identity mismatch', *command)
        self.assertEqual((self.root / 'current').readlink(), Path(f'versions/{first}'))
        self.assertTrue((self.root / 'versions' / second).is_dir())

    def test_failed_real_validation_does_not_publish(self):
        with mock.patch.object(self.manager.CONSUMER, 'check', return_value=1):
            with self.assertRaises(ValueError):
                self.install()
        self.assertEqual(self.run_manager('list')['versions'], [])

    def test_duplicate_version_is_never_overwritten(self):
        self.install()
        with self.assertRaises(ValueError):
            self.install()

    def test_unknown_root_and_symlink_root_are_rejected(self):
        self.root.mkdir()
        (self.root / 'mine').write_text('preserve')
        with self.assertRaises(ValueError):
            self.install()
        link = self.fixture.root / 'link'
        link.symlink_to(self.root, target_is_directory=True)
        with self.assertRaises(ValueError):
            self.manager.manage(link, 'list')
        self.assertEqual((self.root / 'mine').read_text(), 'preserve')

    def test_invalid_and_symlink_versions_are_rejected(self):
        version = self.install()['id']
        with self.assertRaises(ValueError):
            self.run_manager('uninstall', version='../work parent')
        package = self.root / 'versions' / version
        moved = self.root / 'moved'
        package.rename(moved)
        package.symlink_to(moved, target_is_directory=True)
        with self.assertRaises(ValueError):
            self.run_manager('uninstall', version=version)

    def test_tampered_binary_cannot_be_activated(self):
        version = self.install()['id']
        (self.root / 'versions' / version / 'bin/kovenc').write_bytes(b'changed')
        with self.assertRaises(ValueError):
            self.run_manager('use', version=version)
        self.assertFalse((self.root / 'current').exists())

    def test_switch_and_failed_switch_preserve_previous_current(self):
        first = self.install()['id']
        self.run_manager('use', version=first)
        self.archive, self.checksum = self.fixture.package(
            mutate=lambda files, manifest: manifest.update(source_commit='b' * 40))
        second = self.install()['id']
        with mock.patch.object(self.manager.os, 'replace', side_effect=OSError('publish failed')):
            with self.assertRaises(OSError):
                self.run_manager('use', version=second)
        self.assertEqual(self.run_manager('list')['current'], first)
        self.run_manager('use', version=second)
        self.assertEqual(self.run_manager('list')['current'], second)

    def test_host_failure_preserves_active_version(self):
        first = self.install()['id']
        self.run_manager('use', version=first)
        self.archive, self.checksum = self.fixture.package(
            mutate=lambda files, manifest: manifest.update(source_commit='b' * 40))
        second = self.install()['id']
        with mock.patch.object(self.manager, 'check_host', side_effect=ValueError('host mismatch')):
            with self.assertRaises(ValueError):
                self.run_manager('use', version=second)
        self.assertEqual(self.run_manager('list')['current'], first)

    def test_failed_publication_leaves_no_version(self):
        with mock.patch.object(Path, 'rename', side_effect=OSError('publish failed')):
            with self.assertRaises(OSError):
                self.install()
        self.assertEqual(self.run_manager('list')['versions'], [])

    def test_published_install_reports_success_with_cleanup_warning(self):
        with mock.patch.object(self.manager.shutil, 'rmtree', side_effect=PermissionError('cleanup')):
            result = self.install()
        self.assertIn('cleanup_warning', result)
        self.assertEqual(self.run_manager('list')['versions'][0]['id'], result['id'])

    def test_successful_switch_has_no_post_commit_directory_cleanup(self):
        version = self.install()['id']
        with mock.patch.object(self.manager.shutil, 'rmtree', side_effect=PermissionError('cleanup')):
            self.run_manager('use', version=version)
        self.assertEqual(self.run_manager('list')['current'], version)

    def test_activation_ignores_unlisted_python_bytecode(self):
        import importlib.util
        import os
        import py_compile
        version = self.install()['id']
        package = self.root / 'versions' / version
        source = package / 'tools/preview_host.py'
        original, timestamp = source.read_bytes(), source.stat().st_mtime
        injected = b"raise RuntimeError('unverified cache executed')\n"
        self.assertLess(len(injected), len(original))
        source.write_bytes(injected + b' ' * (len(original) - len(injected)))
        os.utime(source, (timestamp, timestamp))
        py_compile.compile(str(source), doraise=True)
        source.write_bytes(original)
        os.utime(source, (timestamp, timestamp))
        self.assertTrue(Path(importlib.util.cache_from_source(str(source))).exists())
        self.host.stop()
        self.run_manager('use', version=version)
        self.assertEqual(self.run_manager('list')['current'], version)

    def test_partial_uninstall_cleanup_preserves_manager_state(self):
        active = self.install()["id"]
        self.run_manager("use", version=active)
        self.archive, self.checksum = self.fixture.package(
            mutate=lambda files, manifest: manifest.update(source_commit="b" * 40))
        inactive = self.install()["id"]

        def interrupted_cleanup(path):
            [manifest] = Path(path).rglob("manifest.json")
            manifest.unlink()
            raise PermissionError("version files could not be fully cleaned")

        with mock.patch.object(self.manager.shutil, "rmtree", side_effect=interrupted_cleanup):
            result = self.run_manager("uninstall", version=inactive)
        self.assertEqual(result["removed"], inactive)
        [retained] = self.root.glob(".uninstall-*")
        self.assertIn(str(retained), result["cleanup_warning"])
        self.assertTrue((retained / inactive / "bin/kovenc").is_file())
        versions = self.run_manager("list")
        self.assertEqual(versions["current"], active)
        self.assertEqual([entry["id"] for entry in versions["versions"]], [active])
        self.assertEqual((self.root / "current/bin/kovenc").read_bytes(), b"mock binary")
        self.assertEqual(self.install()["id"], inactive)

    def test_failed_uninstall_rename_keeps_installed_version(self):
        version = self.install()["id"]
        with mock.patch.object(Path, "rename", side_effect=OSError("rename failed")):
            with self.assertRaisesRegex(OSError, "rename failed"):
                self.run_manager("uninstall", version=version)
        self.assertEqual(self.run_manager("list")["versions"][0]["id"], version)
        self.assertEqual((self.root / "versions" / version / "bin/kovenc").read_bytes(), b"mock binary")
        self.assertEqual(list(self.root.glob(".uninstall-*")), [])

    def test_concurrent_operation_is_rejected(self):
        import fcntl
        self.install()
        with (self.root / '.lock').open('rb') as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            with self.assertRaises(ValueError):
                self.run_manager('list')


if __name__ == '__main__':
    unittest.main()
