"""公共合流的原生次序与提前返回正控应当能独立证伪。"""

import contextlib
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
EMPTY = (0, b'', b'')
MATCH = (0, GOLDEN, b'')
DEFERRED = {
    (ORIGINAL, 'check'): (2, b'', b'error: check failed: ownership analysis contains deferred codegen facts\n'),
    (ORIGINAL, 'run'): (2, b'', b'error: native build failed: ownership analysis contains deferred codegen facts\n'),
}


class CleanupDriftReplay(unittest.TestCase):
    def probe(self, changes, mutate=None, compiler_path=sys.executable):
        results = {(name, op): value for name in (ORIGINAL, CONTROL)
                   for op, value in [('check', EMPTY), ('run', MATCH)]}
        results.update(changes)
        seen = []
        directories = []

        def compiler(args, *, cwd, **kwargs):
            executable, op, filename = args
            self.assertEqual(Path(executable), Path(compiler_path).resolve())
            source = Path(cwd) / filename
            self.assertEqual(source.read_bytes(), (CASES / filename).read_bytes())
            self.assertNotEqual(Path(cwd).resolve(), CASES.resolve())
            seen.append((filename, op))
            directories.append(Path(cwd))
            if mutate and (filename, op) == (ORIGINAL, 'check'):
                mutate(source)
            outcome = results[filename, op]
            if isinstance(outcome, Exception):
                raise outcome
            return subprocess.CompletedProcess(args, *outcome)

        output = io.StringIO()
        with patch('subprocess.run', side_effect=compiler), contextlib.redirect_stdout(output):
            status = replay.main(['--compiler', str(compiler_path)])
        self.assertCountEqual(seen, results)
        self.assertEqual(len(set(directories)), 4)
        return status, json.loads(output.getvalue())

    def test_known_deferred_and_byte_exact_recovery_are_distinct(self):
        for outcome, wanted in [(DEFERRED, 'KNOWN_DEFERRED'), ({}, 'RECOVERED')]:
            with self.subTest(wanted=wanted):
                code, report = self.probe(outcome)
                self.assertEqual((code, report['status']), (0, wanted))
                run = report['cases'][ORIGINAL]['run']
                expected = outcome.get((ORIGINAL, 'run'), MATCH)
                self.assertEqual((run['returncode'], run['stdout'], run['stderr']),
                                 (expected[0], expected[1].decode(), expected[2].decode()))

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
