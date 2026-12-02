"""Synthetic macOS arm64 Homebrew libzstd drift; no claim of ABI or provenance."""
import copy
import importlib.util
from pathlib import Path
import unittest


class DarwinLibzstdCompatibilityTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        path = Path(__file__).resolve().parents[1] / 'preview_host.py'
        spec = importlib.util.spec_from_file_location('zstd_host', path)
        cls.module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(cls.module)

    def setUp(self):
        self.producer = {
            'system': 'Darwin', 'arch': 'arm64', 'os_version': '15.7',
            'minimum_os': '15.0', 'llvm_version': '21.1.8',
            'llvm_prefix': '/opt/homebrew/opt/llvm@21',
            'c_driver': {'path': '/usr/bin/clang', 'version': 'Apple clang 17'},
            'sdk': 'macosx15.5', 'sdk_path': '/Applications/Xcode.app/SDK',
            'libraries': [
                {'name': '/opt/homebrew/opt/llvm@21/lib/libLLVM.dylib',
                 'resolved': '/opt/homebrew/Cellar/llvm@21/21.1.8_1/lib/libLLVM.dylib',
                 'sha256': 'a' * 64},
                {'name': '/opt/homebrew/opt/zstd/lib/libzstd.1.dylib',
                 'resolved': '/opt/homebrew/Cellar/zstd/1.5.7_1/lib/libzstd.1.5.7.dylib',
                 'sha256': 'b' * 64}],
        }
        self.consumer = copy.deepcopy(self.producer)
        self.consumer['libraries'][1]['resolved'] = '/opt/homebrew/Cellar/zstd/1.6.0/lib/libzstd.1.6.0.dylib'
        self.consumer['libraries'][1]['sha256'] = 'c' * 64

    def test_zstd_drift_both_directions_preserves_measured_evidence(self):
        original = copy.deepcopy((self.producer, self.consumer))
        self.assertEqual([], self.module.compare_hosts(self.producer, self.consumer))
        self.assertEqual([], self.module.compare_hosts(self.consumer, self.producer))
        self.assertEqual(original, (self.producer, self.consumer))

    def test_same_hash_and_reordered_closure_still_pass(self):
        self.assertEqual([], self.module.compare_hosts(self.producer, self.producer))
        self.consumer['libraries'].reverse()
        self.assertEqual([], self.module.compare_hosts(self.producer, self.consumer))

    def test_llvm_dylib_and_other_libraries_remain_strict(self):
        consumer = copy.deepcopy(self.consumer)
        consumer['libraries'][0]['sha256'] = 'd' * 64
        self.assertTrue(self.module.compare_hosts(self.producer, consumer))

    def test_zstd_identity_cellar_path_and_hash_are_required(self):
        for side in (0, 1):
            for key, value in [('name', '/opt/homebrew/opt/zstd/lib/libzstd.2.dylib'),
                               ('resolved', '/tmp/zstd/1.6.0/lib/libzstd.1.6.0.dylib'),
                               ('resolved', '/opt/homebrew/Cellar/zstd/2.0.0/lib/libzstd.2.0.0.dylib'),
                               ('sha256', ''), ('sha256', 'not-a-sha256')]:
                pair = copy.deepcopy([self.producer, self.consumer])
                pair[side]['libraries'][1][key] = value
                with self.subTest(side=side, key=key, value=value):
                    self.assertTrue(self.module.compare_hosts(*pair))

    def test_non_darwin_arm64_does_not_receive_zstd_exception(self):
        producer = copy.deepcopy(self.producer)
        consumer = copy.deepcopy(self.consumer)
        producer['arch'] = 'x86_64'
        consumer['arch'] = 'x86_64'
        self.assertTrue(self.module.compare_hosts(producer, consumer))


if __name__ == '__main__':
    unittest.main()
