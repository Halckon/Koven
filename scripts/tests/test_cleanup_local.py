import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from scripts import cleanup_local as cleanup


class CleanupTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)

    def build(self):
        path = self.root / 'koven-probe' / 'target'
        path.mkdir(parents=True)
        (path / '.rustc_info.json').write_text('{}')
        (path / 'CACHEDIR.TAG').write_text('cache')
        (path / 'debug').mkdir()
        for p in [*path.rglob('*'), path]:
            os.utime(p, (1, 1))
        return path

    def test_only_old_cargo_roots_are_selected(self):
        path = self.build()
        self.assertEqual(cleanup.build_roots(self.root, 100), [path])
        (path / 'debug' / 'new').write_text('active')
        self.assertEqual(cleanup.build_roots(self.root, 100), [])

    def test_symlink_and_source_are_never_build_candidates(self):
        path = self.build()
        (path / 'Cargo.toml').write_text('[package]')
        self.assertEqual(cleanup.build_roots(self.root, 100), [])
        (path / 'Cargo.toml').unlink()
        (path / 'escape').symlink_to(self.root)
        self.assertEqual(cleanup.build_roots(self.root, 100), [])

    def test_nested_source_and_patches_protect_entire_cache(self):
        path = self.build()
        for name in ('backup/Cargo.toml', 'debug/main.rs', 'debug/main.ko', 'fix.patch'):
            item = path / name
            item.parent.mkdir(exist_ok=True)
            item.write_text('irreplaceable')
            for node in [*path.rglob('*'), path]:
                os.utime(node, (1, 1))
            self.assertEqual(cleanup.build_roots(self.root, 100), [])
            cleanup.remove_build(path, 100, [], True)
            self.assertEqual(item.read_text(), 'irreplaceable')
            item.unlink()

    def test_registered_worktree_cache_is_not_selected(self):
        path = self.build()
        self.assertEqual(cleanup.build_roots(self.root, 100, [path.parent]), [])

    def test_dry_run_preserves_and_apply_rechecks_age_and_use(self):
        path = self.build()
        cleanup.remove_build(path, 100, [], False)
        self.assertTrue(path.exists())
        cleanup.remove_build(path, 100, [path / 'debug'], True)
        self.assertTrue(path.exists())
        (path / 'new').write_text('new')
        cleanup.remove_build(path, 100, [], True)
        self.assertTrue(path.exists())
        (path / 'new').unlink()
        os.utime(path, (1, 1))
        cleanup.remove_build(path, 100, [], True)
        self.assertFalse(path.exists())

    def test_real_git_preview_then_apply_preserves_unmerged_and_dirty(self):
        remote = self.root / 'remote'
        repo = self.root / 'repo'
        subprocess.run(['git', 'init', '--bare', str(remote)], check=True, capture_output=True)
        subprocess.run(['git', 'clone', str(remote), str(repo)], check=True, capture_output=True)
        def git(*args):
            return subprocess.check_output(['git', '-C', str(repo), *args], text=True,
                                           stderr=subprocess.DEVNULL)
        git('config', 'user.email', 'test@example.invalid')
        git('config', 'user.name', 'Test')
        git('checkout', '-b', 'main')
        (repo / 'source').write_text('initial')
        git('add', 'source')
        git('commit', '-m', 'initial')
        git('push', 'origin', 'main')
        removable = self.root / 'merged tree'
        dirty = self.root / 'dirty tree'
        git('worktree', 'add', '-b', 'merged', str(removable))
        git('worktree', 'add', '-b', 'dirty', str(dirty))
        (dirty / 'keep').write_text('uncommitted')
        duplicate = self.root / 'duplicate tree'
        git('worktree', 'add', '--force', str(duplicate), 'dirty')
        git('worktree', 'lock', str(dirty))
        git('checkout', '-b', 'unmerged')
        (repo / 'source').write_text('local work')
        git('commit', '-am', 'unmerged change')
        git('checkout', 'main')
        with patch.object(cleanup, 'open_paths', return_value=[]), \
                patch.object(cleanup, 'build_roots', return_value=[]):
            preview = cleanup.cleanup(repo.resolve(), 100, False)
            self.assertTrue(removable.exists())
            self.assertIn({'kind': 'branch', 'name': 'refs/heads/merged'}, preview['actions'])
            applied = cleanup.cleanup(repo.resolve(), 100, True)
            self.assertEqual(preview['actions'], applied['actions'])
        self.assertFalse(removable.exists())
        self.assertTrue((dirty / 'keep').exists())
        self.assertIn('refs/heads/unmerged', git('show-ref', '--heads'))
        self.assertNotIn('refs/heads/merged', git('show-ref', '--heads'))

    def test_open_path_failure_stops_cleanup(self):
        with patch.object(cleanup, 'command', side_effect=RuntimeError('lsof failed')):
            with self.assertRaises(RuntimeError):
                cleanup.open_paths()

    def test_worktree_cleanliness_includes_ignored_files(self):
        repo = self.root / 'repo'
        repo.mkdir()
        def git(*args):
            return subprocess.check_output(['git', '-C', str(repo), *args], text=True)
        git('init', '-b', 'main')
        git('config', 'user.email', 'test@example.invalid')
        git('config', 'user.name', 'Test')
        (repo / '.gitignore').write_text('target/\n')
        git('add', '.gitignore')
        git('commit', '-m', 'initial')
        self.assertTrue(cleanup.clean(repo))
        (repo / 'target').mkdir()
        (repo / 'target' / 'keep').write_text('untracked cache')
        self.assertFalse(cleanup.clean(repo))


if __name__ == '__main__':
    unittest.main()
