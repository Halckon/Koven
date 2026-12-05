"""公共合流的原生次序与提前返回正控应当能独立证伪。"""

import contextlib
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from scripts.loan_kernel import cleanup_drift_replay as replay


CASES = Path(__file__).resolve().parents[1] / 'loan_kernel' / 'differential_cases'
ORIGINAL = 'cleanup-conditional-after-join.ko'
CONTROL = 'cleanup-conditional-early-return-control.ko'
GOLDEN = (CASES / CONTROL).with_suffix('.stdout').read_bytes()
FIRST = 'cleanup-original-first.ko'
LAST = 'cleanup-unrelated-first.ko'
REVERSED = b'moved\nconsume\noriginal\njoin\nunrelated\nretained\njoin\noriginal\nunrelated\n'
ORDER_SOURCES = {
    FIRST: '067a941bc0f6c3e9b58a7826d969359122b9b113d58f9adf7d733ee57749ef9a',
    LAST: '23e7f3dbe860330bb309d0970d2e50b3c59a3fcb2e42302f96a20e3cde73ac7e',
}
EMPTY = (0, b'', b'')
MATCH = (0, GOLDEN, b'')
DEFERRED = {
    (ORIGINAL, 'check'): (2, b'', b'error: check failed: ownership analysis contains deferred codegen facts\n'),
    (ORIGINAL, 'run'): (2, b'', b'error: native build failed: ownership analysis contains deferred codegen facts\n'),
}


class CleanupDriftReplay(unittest.TestCase):
    def probe(self, changes, mutate=None, compiler_path=sys.executable, *, order=False):
        outputs = {FIRST: GOLDEN, LAST: REVERSED} if order else {ORIGINAL: GOLDEN, CONTROL: GOLDEN}
        results = {(name, op): value for name, golden in outputs.items()
                   for op, value in [('check', EMPTY), ('run', (0, golden, b''))]}
        results.update(changes)
        seen = []
        directories = []

        def compiler(args, *, cwd, **kwargs):
            executable, op, filename = args
            self.assertEqual(Path(executable), Path(compiler_path).resolve())
            source = Path(cwd) / filename
            if order:
                self.assertEqual(hashlib.sha256(source.read_bytes()).hexdigest(), ORDER_SOURCES[filename])
            else:
                self.assertEqual(source.read_bytes(), (CASES / filename).read_bytes())
            self.assertNotEqual(Path(cwd).resolve(), CASES.resolve())
            seen.append((filename, op))
            directories.append(Path(cwd))
            if mutate and len(seen) == 1:
                mutate(source)
            outcome = results[filename, op]
            if isinstance(outcome, Exception):
                raise outcome
            return subprocess.CompletedProcess(args, *outcome)

        output = io.StringIO()
        with patch('subprocess.run', side_effect=compiler), contextlib.redirect_stdout(output):
            args = ['--compiler', str(compiler_path)]
            status = replay.main(args + (['--declaration-order'] if order else []))
        self.assertCountEqual(seen, results)
        self.assertEqual(len(set(directories)), 4)
        return status, json.loads(output.getvalue())

    def test_known_deferred_and_byte_exact_recovery_are_distinct(self):
        for outcome, wanted in [(DEFERRED, 'KNOWN_DEFERRED'), ({}, 'RECOVERED')]:
            with self.subTest(wanted=wanted):
                code, report = self.probe(outcome)
                self.assertEqual((code, report['status']), (0, wanted))
                self.assertEqual(set(report), {'compiler_sha256', 'golden_sha256', 'cases', 'status'})
                self.assertEqual(set(report['cases']), {ORIGINAL, CONTROL})
                run = report['cases'][ORIGINAL]['run']
                expected = outcome.get((ORIGINAL, 'run'), MATCH)
                self.assertEqual((run['returncode'], run['stdout'], run['stderr']),
                                 (expected[0], expected[1].decode(), expected[2].decode()))

    def test_declaration_order_reports_each_variant_without_claiming_recovery(self):
        for blocked, wanted in [((), 'MATCHED'), ((FIRST,), 'MIXED'), ((LAST,), 'MIXED'),
                                ((FIRST, LAST), 'KNOWN_DEFERRED')]:
            with self.subTest(blocked=blocked):
                changes = {(name, op): DEFERRED[ORIGINAL, op]
                           for name in blocked for op in ('check', 'run')}
                code, report = self.probe(changes, order=True)
                self.assertEqual((code, report['mode'], report['status']), (0, 'declaration-order', wanted))
                self.assertEqual(set(report['cases']), {FIRST, LAST})
                for name, golden in [(FIRST, GOLDEN), (LAST, REVERSED)]:
                    case = report['cases'][name]
                    self.assertEqual(case['source_sha256'], ORDER_SOURCES[name])
                    self.assertEqual(case['golden_sha256'], hashlib.sha256(golden).hexdigest())
                    self.assertEqual(case['status'], 'KNOWN_DEFERRED' if name in blocked else 'MATCHED')

    def test_swapped_drops_partial_results_or_changed_inputs_fail_the_pair(self):
        for name, result in [(FIRST, (0, REVERSED, b'')), (LAST, MATCH),
                             (LAST, (0, REVERSED.rstrip(), b'')), (FIRST, DEFERRED[ORIGINAL, 'run']),
                             (LAST, (0, REVERSED, b'warning'))]:
            with self.subTest(name=name, result=result):
                code, report = self.probe({(name, 'run'): result}, order=True)
                self.assertEqual((code, report['status'], report['cases'][name]['status']),
                                 (1, 'FAILED', 'FAILED'))
        code, report = self.probe({}, Path.unlink, order=True)
        self.assertEqual((code, report['status']), (1, 'FAILED'))
        with tempfile.TemporaryDirectory() as directory:
            compiler = Path(directory) / 'kovenc'
            compiler.write_bytes(b'first')
            code, report = self.probe({}, lambda _: compiler.write_bytes(b'second'), compiler, order=True)
            self.assertEqual((code, report['status']), (1, 'FAILED'))

    def test_order_variants_require_unambiguous_source_and_output_fragments(self):
        source = (CASES / ORIGINAL).read_bytes()
        for contents, golden in [(source + source, GOLDEN), (source, GOLDEN.rstrip())]:
            with self.subTest(), self.assertRaises(ValueError):
                replay.declaration_cases(contents, golden)

    def test_partial_recovery_or_wrong_operational_error_is_a_change(self):
        for key, value in [((ORIGINAL, 'check'), EMPTY), ((ORIGINAL, 'run'), MATCH),
                           ((ORIGINAL, 'run'), DEFERRED[ORIGINAL, 'check']),
                           ((ORIGINAL, 'run'), (2, b'unexpected', DEFERRED[ORIGINAL, 'run'][2])),
                           ((ORIGINAL, 'check'), (2, b'', DEFERRED[ORIGINAL, 'check'][2] + b'extra\n'))]:
            with self.subTest(key=key, value=value):
                code, report = self.probe({**DEFERRED, key: value})
                self.assertNotEqual(code, 0)
                self.assertEqual(report['status'], 'FAILED')

    def test_order_and_clean_streams_matter_for_both_programs(self):
        lines = GOLDEN.splitlines(keepends=True)
        lines[-2:] = reversed(lines[-2:])
        for name in [ORIGINAL, CONTROL]:
            for op, value in [('run', (0, b''.join(lines), b'')), ('run', (0, GOLDEN, b'warning')),
                              ('check', (0, b'unexpected', b''))]:
                for original in ([{}, DEFERRED] if name == CONTROL else [{}]):
                    with self.subTest(name=name, op=op, value=value, original=original):
                        code, report = self.probe({**original, (name, op): value})
                        self.assertNotEqual(code, 0)
                        self.assertEqual(report['status'], 'FAILED')

    def test_timeout_keeps_partial_non_utf8_and_still_runs_the_other_commands(self):
        code, report = self.probe({(ORIGINAL, 'check'): subprocess.TimeoutExpired(
            'kovenc', 30, output=b'\xff', stderr=b'partial')})
        self.assertNotEqual(code, 0)
        check = report['cases'][ORIGINAL]['check']
        self.assertIsNone(check['returncode'])
        self.assertEqual((check['stdout'], check['stderr']), ({'base64': '/w=='}, 'partial'))
        self.assertEqual(check['error'], 'TIMEOUT')

    def test_changed_or_removed_source_cannot_claim_recovery_under_its_original_digest(self):
        for mutate in [lambda source: source.write_bytes((CASES / CONTROL).read_bytes()), Path.unlink]:
            with self.subTest(mutate=mutate):
                code, report = self.probe({}, mutate)
                self.assertNotEqual(code, 0)
                self.assertEqual(report['status'], 'FAILED')
                check = report['cases'][ORIGINAL]['check']
                self.assertTrue(check['input_changed'])
                self.assertEqual((check['returncode'], check['stdout'], check['stderr']), (0, '', ''))
                self.assertEqual(report['cases'][ORIGINAL]['run']['stdout'], GOLDEN.decode())

    def test_compiler_link_to_a_regular_file_works_but_a_fifo_is_never_hashed(self):
        with tempfile.TemporaryDirectory() as directory:
            link = Path(directory) / 'kovenc'
            link.symlink_to(sys.executable)
            self.assertEqual(self.probe(DEFERRED, compiler_path=link)[0], 0)
            fifo = Path(directory) / 'compiler.pipe'
            os.mkfifo(fifo)
            output = io.StringIO()
            with patch.object(replay, 'sha256', side_effect=AssertionError('hashing a FIFO can block')), \
                    contextlib.redirect_stdout(output):
                status = replay.main(['--compiler', str(fifo)])
            self.assertNotEqual(status, 0)
            self.assertEqual(json.loads(output.getvalue())['status'], 'FAILED')

    def test_a_rebuilt_compiler_cannot_combine_results_from_two_binaries(self):
        with tempfile.TemporaryDirectory() as directory:
            compiler = Path(directory) / 'kovenc'
            compiler.write_bytes(b'first build')
            replacement = compiler.with_suffix('.new')
            replacement.write_bytes(b'second build')
            code, report = self.probe({}, lambda _: replacement.replace(compiler), compiler)
        self.assertNotEqual(code, 0)
        self.assertEqual(report['status'], 'FAILED')
        self.assertNotEqual(report['compiler_sha256'], report['final_compiler_sha256'])
        self.assertEqual(report['cases'][ORIGINAL]['run']['stdout'], GOLDEN.decode())
