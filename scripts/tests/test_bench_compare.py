"""Verify report-only, per-program interpretation of a single sampling session."""

import copy
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parents[1] / 'bench_compare.py'
sys.path.insert(0, str(SCRIPT.parent))

from bench_compare import markdown, summarize


def invocation(ms, rss=8192):
    return dict(ok=True, exit_code=0, timed_out=False, wall_ms=ms, cpu_ms=ms, peak_rss_kib=rss)


def session(rounds=10, paired=True):
    compilers = {s: dict(revision=('a' if s == 'base' else 'b') * 40, profile='release',
                         rustc='test', llvm='test', sha256=('a' if s == 'base' else 'b') * 64)
                 for s in (['base', 'head'] if paired else ['head'])}
    raw = dict(schema='koven-bench-raw/1', protocol='v1', host=dict(os='linux', arch='x86_64'),
               config=dict(rounds=rounds, warm_runs=2, order='AB/BA' if paired else 'single'),
               compilers=compilers, programs={'example': dict(tier=1, source_sha256='c' * 64,
                       expected_sha256='d' * 64, runtime_aggregate=True)}, samples=[])
    for r in range(rounds + 1):
        sides = list(compilers)
        if r and r % 2 == 0:
            sides.reverse()
        for side in sides:
            ms = 100 if side == 'base' else 150
            raw['samples'].append(dict(round=r, side=side, program='example', ok=True,
                check=invocation(ms), build=invocation(ms + 25), artifact_bytes=65536,
                first_run=invocation(41), warm_runs=[] if r == 0 else [invocation(3), invocation(5)]))
    return raw


class Comparison(unittest.TestCase):
    def metrics(self, raw):
        return summarize(raw)['programs']['example']['metrics']

    def test_linux_runtime_rss_requires_isolated_measurement(self):
        raw = session()
        for s in raw['samples']:
            for run in s['warm_runs']:
                run['peak_rss_kib'] = 8192 if s['side'] == 'base' else 16384
        row = self.metrics(raw)['run_peak_rss_kib']
        self.assertEqual(row['status'], 'rss_unreliable')
        self.assertEqual(row['head']['median'], 16384)
        self.assertIn('RSS 不可判读', markdown(summarize(raw)))
        raw['config']['runtime_measurement'] = 'linux-fork-wait4'
        self.assertEqual(self.metrics(raw)['run_peak_rss_kib']['status'], 'increase')
        raw['samples'][2]['warm_runs'][0]['peak_rss_kib'] = 0
        self.assertEqual(self.metrics(raw)['run_peak_rss_kib']['status'], 'rss_unreliable')
        raw['samples'][2]['ok'] = False
        self.assertEqual(self.metrics(raw)['run_peak_rss_kib']['status'], 'failed')
        raw['host']['os'] = 'macos'
        with self.assertRaises(ValueError):
            self.metrics(raw)

    def test_formal_statistics_distinguish_first_and_warm_and_ignore_warmup(self):
        raw = session()
        raw['samples'][0]['check']['wall_ms'] = 99999
        metrics = self.metrics(raw)
        self.assertEqual(metrics['run_wall_ms']['head'], dict(n=20, median=4, mad=1, min=3, max=5))
        self.assertEqual(metrics['first_run_ms']['head']['n'], 10)
        self.assertEqual(metrics['check_wall_ms']['base']['max'], 100)
        self.assertEqual(metrics['check_wall_ms']['status'], 'increase')

    def test_decrease_threshold_and_noise_are_checked_in_native_units(self):
        raw = session()
        for s in raw['samples']:
            s['check']['wall_ms'] = 200 if s['side'] == 'base' else 150
            s['build']['peak_rss_kib'] = 32768 if s['side'] == 'base' else 49152
        metrics = self.metrics(raw)
        self.assertEqual(metrics['check_wall_ms']['status'], 'decrease')
        self.assertEqual(metrics['build_peak_rss_kib']['status'], 'within_threshold')
        raw['samples'][-1]['check']['wall_ms'] = 5000
        self.assertEqual(self.metrics(raw)['check_wall_ms']['status'], 'noisy')

    def test_noise_explains_range_and_ties_with_exact_formal_hot_run(self):
        raw = session()
        for cycle in raw['samples']:
            if cycle['side'] != 'head' or cycle['round'] == 0:
                continue
            if cycle['round'] == 1:
                cycle['ok'] = False  # The first usable tied minimum occurs in round two.
            if cycle['round'] == 8:
                cycle['warm_runs'][1].update(wall_ms=100, cpu_ms=7)
            if cycle['round'] == 2:
                del cycle['warm_runs'][0]['cpu_ms']
        summary = summarize(raw)
        row = summary['programs']['example']['metrics']['run_wall_ms']
        self.assertEqual(row['status'], 'failed')
        self.assertEqual(row['noisy_sides'], ['head'])
        detail = row['noise_details']['head']
        self.assertEqual(detail['rules'], ['range'])
        self.assertEqual(detail['min'], dict(round=2, warm_run=1, cpu_ms=None))
        self.assertEqual(detail['max'], dict(round=8, warm_run=2, cpu_ms=7))
        report = markdown(summary)
        self.assertIn('range', report)
        self.assertIn('第8轮热跑2', report)
        self.assertIn('CPU 7 ms', report)

    def test_noise_reports_both_rules_and_handles_resource_units(self):
        raw = session()
        for cycle in raw['samples']:
            if cycle['side'] == 'base':
                high = cycle['round'] % 2
                cycle['build'].update(wall_ms=150 if high else 50, cpu_ms=77 if high else 20,
                                      peak_rss_kib=5000 if high else 3000)
                cycle['artifact_bytes'] += high
        metrics = self.metrics(raw)
        self.assertEqual(metrics['build_wall_ms']['noise_details']['base'], {
            'rules': ['mad', 'range'], 'min': {'round': 2, 'cpu_ms': 20},
            'max': {'round': 1, 'cpu_ms': 77}})
        self.assertEqual(metrics['build_cpu_ms']['noise_details']['base']['max'], {'round': 1, 'cpu_ms': 77})
        self.assertEqual(metrics['build_peak_rss_kib']['noise_details']['base'], {'rules': ['mad', 'range']})
        self.assertEqual(metrics['artifact_bytes']['noise_details']['base'], {'rules': ['size_changed']})

    def test_difference_must_exceed_sum_of_mads_even_when_above_absolute_and_relative_lines(self):
        raw = session()
        for cycle in raw['samples']:
            center = 1000 if cycle['side'] == 'base' else 1130
            cycle['check']['wall_ms'] = center + (80 if cycle['round'] % 2 else -80)
        row = self.metrics(raw)['check_wall_ms']
        self.assertEqual(row['delta'], 130)
        self.assertEqual(row['noisy_sides'], [])
        self.assertEqual(row['status'], 'within_threshold')

    def test_unbalanced_or_non_interleaved_session_is_rejected(self):
        with self.assertRaises(ValueError):
            self.metrics(session(rounds=11))
        raw = session()
        raw['programs']['example_2'] = dict(raw['programs']['example'])
        # Grouping all observations by program loses the round-robin protection.
        raw['samples'] += [dict(s, program='example_2') for s in raw['samples']]
        with self.assertRaises(ValueError):
            self.metrics(raw)

    def test_single_session_and_short_pilot_never_assign_a_direction(self):
        self.assertEqual(self.metrics(session(paired=False))['check_wall_ms']['status'], 'single')
        self.assertEqual(self.metrics(session(rounds=2))['check_wall_ms']['status'], 'insufficient')

    def test_require_traceable_compilers_host_and_benchmark_inputs(self):
        for path, invalid in (
                (('compilers', 'base', 'revision'), '1234567'),
                (('compilers', 'head', 'sha256'), 'g' * 64),
                (('compilers', 'head', 'llvm'), ''),
                (('host', 'os'), 'unknown'), (('host', 'arch'), 'unknown'),
                (('programs', 'example', 'source_sha256'), 'c' * 63),
                (('programs', 'example', 'expected_sha256'), '')):
            for remove in (False, True):
                raw = session()
                parent = raw
                for key in path[:-1]:
                    parent = parent[key]
                if remove:
                    del parent[path[-1]]
                else:
                    parent[path[-1]] = invalid
                with self.subTest(path=path, remove=remove), self.assertRaises(ValueError):
                    self.metrics(raw)

    def test_two_revisions_with_identical_binaries_are_labeled_as_calibration(self):
        raw = session()
        raw['compilers']['head']['sha256'] = raw['compilers']['base']['sha256']
        summary = summarize(raw)
        self.assertEqual(summary['comparison'], 'same_binary')
        self.assertEqual(summary['programs']['example']['metrics']['check_wall_ms']['status'], 'calibration_drift')
        self.assertIn('同一二进制', markdown(summary))
        self.assertEqual(summarize(session())['comparison'], 'different_binaries')

    def test_mismatched_build_settings_cannot_support_a_compiler_comparison(self):
        for key in ('profile', 'rustc', 'llvm'):
            with self.subTest(key=key):
                raw = session()
                raw['compilers']['head'][key] = 'different'
                with self.assertRaisesRegex(ValueError, key):
                    self.metrics(raw)

    def test_unknown_build_metadata_retains_statistics_without_a_direction(self):
        for side in ['base', 'head']:
            for key in ['profile', 'rustc', 'llvm']:
                raw = session()
                raw['compilers'][side][key] = 'unknown'
                with self.subTest(side=side, key=key):
                    row = self.metrics(raw)['check_wall_ms']
                    self.assertEqual(row['head']['n'], 10)
                    self.assertEqual(row['status'], 'unknown_toolchain')

    def test_json_cli_rejects_a_report_with_all_identities_removed(self):
        raw = session()
        raw['host'] = {}
        raw['compilers'] = {'base': {}, 'head': {}}
        raw['programs']['example'] = {'tier': 1, 'runtime_aggregate': True}
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / 'invalid.json'
            path.write_text(json.dumps(raw))
            result = subprocess.run([sys.executable, str(SCRIPT), str(path), '--json'],
                                    capture_output=True, text=True)
            self.assertEqual(result.returncode, 2)
            self.assertEqual(result.stdout, '')
            self.assertIn('identity', result.stderr)

    def test_failed_formal_or_warmup_suppresses_directions(self):
        for index in [0, 5]:
            with self.subTest(index=index):
                raw = session()
                raw['samples'][index].update(ok=False, first_run=None, warm_runs=[])
                metrics = self.metrics(raw)
                self.assertEqual(metrics['build_wall_ms']['status'], 'failed')
                self.assertEqual(metrics['run_wall_ms']['status'], 'failed')

    def test_missing_duplicate_out_of_order_and_truncated_hot_sets_are_rejected(self):
        for scenario in ['missing', 'duplicate', 'order', 'hot', 'nan']:
            raw = session()
            if scenario == 'missing':
                raw['samples'].pop()
            elif scenario == 'duplicate':
                raw['samples'].append(copy.deepcopy(raw['samples'][-1]))
            elif scenario == 'order':
                raw['samples'][2:4] = raw['samples'][2:4][::-1]
            elif scenario == 'hot':
                raw['samples'][-1]['warm_runs'].pop()
            else:
                raw['samples'][-1]['build']['wall_ms'] = float('nan')
            with self.subTest(scenario=scenario), self.assertRaises(ValueError):
                self.metrics(raw)

    def test_failed_program_does_not_contaminate_its_neighbors_or_hide_missing_stats(self):
        raw = session()
        raw['programs']['other'] = dict(raw['programs']['example'])
        samples = []
        for r in range(raw['config']['rounds'] + 1):
            original = raw['samples'][2 * r:2 * (r + 1)]
            other = [dict(s, program='other', ok=s['side'] == 'base') for s in original]
            samples.extend(other + original if r % 2 else original + other)
        raw['samples'] = samples
        programs = summarize(raw)['programs']
        failed = programs['other']['metrics']['check_wall_ms']
        self.assertEqual(failed['status'], 'failed')
        self.assertIsNone(failed['head'])
        self.assertNotIn('delta', failed)
        self.assertEqual(programs['example']['metrics']['check_wall_ms']['status'], 'increase')

    def test_runtime_exclusion_and_tiers_do_not_hide_compilation(self):
        raw = session()
        for s in raw['samples']:
            for run in s['warm_runs']:
                run['wall_ms'] = 100 if s['side'] == 'base' else 125
        self.assertEqual(self.metrics(raw)['run_wall_ms']['status'], 'within_threshold')
        raw['programs']['example']['tier'] = 2
        self.assertEqual(self.metrics(raw)['run_wall_ms']['status'], 'increase')
        raw['programs']['example']['runtime_aggregate'] = False
        m = self.metrics(raw)
        self.assertEqual(m['run_wall_ms']['status'], 'descriptive')
        self.assertEqual(m['check_wall_ms']['status'], 'increase')

    def test_cli_accepts_one_raw_and_produces_report_only_output(self):
        with tempfile.TemporaryDirectory() as tmp:
            raw = Path(tmp) / 'raw.json'
            raw.write_text(json.dumps(session()))
            cmd = [sys.executable, str(SCRIPT), str(raw)]
            output = subprocess.run(cmd, capture_output=True, text=True, check=True).stdout
            self.assertIn('example', output)
            self.assertIn('check_wall_ms', output)
            summary = json.loads(subprocess.check_output(cmd + ['--json']))
            self.assertEqual(summary['schema'], 'koven-bench-summary/1')
            self.assertNotEqual(subprocess.run(cmd + [str(raw)], capture_output=True).returncode, 0)
            raw.write_text(json.dumps(summary))
            self.assertNotEqual(subprocess.run(cmd, capture_output=True).returncode, 0)


if __name__ == '__main__':
    unittest.main()
