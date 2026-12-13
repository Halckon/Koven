"""Short check diagnostics must stay distinct from full build/run sessions."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
from test_bench_compare import session
import bench_run
from bench_compare import markdown, summarize


def checks(**kwargs):
    raw = session(**kwargs)
    raw.update(schema='koven-bench-check-raw/1', protocol='check-v1')
    del raw['config']['warm_runs']
    for sample in raw['samples']:
        for field in ('build', 'artifact_bytes', 'first_run', 'warm_runs'):
            del sample[field]
        ms = 25 if sample['side'] == 'base' else 30
        sample['check'].update(wall_ms=ms, cpu_ms=ms - 1, stdout_len=0, stderr_len=0,
                               stdout_b64='', stderr_b64='')
    return raw


def metrics(raw):
    return summarize(raw)['programs']['example']['metrics']


class CheckOnly(unittest.TestCase):
    def test_cli_runs_only_checks_and_retains_failures(self):
        with tempfile.TemporaryDirectory() as tmp:
            output = Path(tmp) / 'raw.json'
            argv = ['bench_run.py', '--head', '/usr/bin/true', '--head-revision', 'a' * 40,
                    '--check-only', '--program', 'word_count', '--rounds', '2', '--output', str(output)]
            with patch.object(sys, 'argv', argv), patch.object(bench_run, 'linux_launcher') as launcher, \
                    patch.object(bench_run, 'invoke', wraps=bench_run.invoke) as invoke:
                self.assertEqual(bench_run.main(), 0)
                launcher.assert_not_called()
                self.assertEqual([c.args[0][1:] for c in invoke.call_args_list], [['check', 'main.ko']] * 3)
            raw = json.loads(output.read_bytes())
            self.assertNotIn('runtime_measurement', raw['config'])
            self.assertNotIn('warm_runs', raw['config'])
            self.assertNotIn('build', raw['samples'][0])
            self.assertEqual(summarize(raw)['schema'], 'koven-bench-check-summary/1')
            cmd = [sys.executable, str(Path(bench_run.__file__)), *argv[1:]]
            for count in ('1', '20'):
                # Python 3.9 argparse treats an explicit small integer default as absent.
                for args in [cmd + ['--warm-runs', count], cmd[:2] + ['--warm-runs', count] + cmd[2:]]:
                    self.assertEqual(subprocess.run(args, capture_output=True).returncode, 2)
            cmd[cmd.index('/usr/bin/true')] = '/usr/bin/false'
            self.assertEqual(subprocess.run(cmd, capture_output=True).returncode, 1)
            failed = summarize(json.loads(output.read_bytes()))['programs']['word_count']
            self.assertEqual(failed['failures']['head'], 3)
            self.assertEqual(failed['metrics']['check_wall_ms']['status'], 'failed')

    def test_consistent_subthreshold_shift_is_a_note_not_a_gate(self):
        raw = checks()
        for direction in ('increase', 'decrease'):
            with self.subTest(direction=direction):
                rows = metrics(raw)
                self.assertEqual(set(rows), {'check_wall_ms', 'check_cpu_ms'})
                self.assertEqual(rows['check_wall_ms']['status'], 'within_threshold')
                self.assertEqual(rows['check_wall_ms']['paired_observation'], direction)
                self.assertEqual(rows['check_cpu_ms']['head']['n'], 10)
                text = markdown(summarize(raw))
                self.assertIn('逐轮同向', text)
                self.assertNotIn('运行时间包含', text)
            for sample in raw['samples']:
                for key in ('wall_ms', 'cpu_ms'):
                    sample['check'][key] = 55 - sample['check'][key]

    def test_exclusions_and_one_discordant_pair_suppress_observations(self):
        for scenario in ('same', 'warmup_failure', 'noisy_cpu', 'noisy_wall', 'cpu_tie',
                         'wall_reversal', 'unknown', 'too_small', 'short', 'single', 'above_floor'):
            raw = checks(paired=scenario != 'single', rounds=2 if scenario == 'short' else 10)
            if scenario == 'same':
                raw['compilers']['head']['sha256'] = raw['compilers']['base']['sha256']
            if scenario == 'unknown':
                raw['compilers']['head']['rustc'] = 'unknown'
            if scenario == 'warmup_failure':
                raw['samples'][0]['ok'] = False
            if scenario in ('noisy_cpu', 'noisy_wall', 'cpu_tie', 'wall_reversal'):
                key, value = {'noisy_cpu': ('cpu_ms', 99), 'noisy_wall': ('wall_ms', 99),
                              'cpu_tie': ('cpu_ms', 24), 'wall_reversal': ('wall_ms', 24)}[scenario]
                raw['samples'][3]['check'][key] = value
            if scenario in ('too_small', 'above_floor'):
                for sample in raw['samples']:
                    if sample['side'] == 'head':
                        sample['check']['wall_ms'] = 27.5 if scenario == 'too_small' else 60
            with self.subTest(scenario=scenario):
                rows = metrics(raw)
                self.assertNotIn('paired_observation', rows['check_wall_ms'])
                if scenario == 'noisy_cpu':
                    self.assertEqual(rows['check_cpu_ms']['noise_details']['head']['max']['round'], 1)
                if scenario == 'above_floor':
                    self.assertEqual(rows['check_wall_ms']['status'], 'increase')

    def test_relative_and_combined_mad_boundaries_are_strict(self):
        for boundary in ('decimal_tenth', 'mad_sum'):
            raw = checks()
            for sample in raw['samples']:
                head = sample['side'] == 'head'
                if boundary == 'decimal_tenth':
                    ms = 22.44 if head else 20.4
                else:
                    # Both sides have MAD 1. The shift of 2 exceeds 10% of 19 but ties their sum.
                    ms = 18 + 2 * (sample['round'] % 2) + (2 if head else 0)
                sample['check']['wall_ms'] = ms
            with self.subTest(boundary=boundary):
                self.assertNotIn('paired_observation', metrics(raw)['check_wall_ms'])

    def test_mixed_sessions_and_nonempty_output_are_rejected(self):
        for case in ('schema', 'config', 'runtime', 'sample', 'stdout', 'stderr'):
            raw = checks()
            if case == 'schema':
                raw['schema'] = 'koven-bench-raw/1'
            elif case in ('config', 'runtime'):
                raw['config']['warm_runs' if case == 'config' else 'runtime_measurement'] = 1
            elif case == 'sample':
                raw['samples'][0]['build'] = {}
            else:
                raw['samples'][0]['check'][case + '_b64'] = 'eA=='
            with self.subTest(case=case), self.assertRaises(ValueError):
                summarize(raw)
